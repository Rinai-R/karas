package hc

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os/exec"
	"strings"
	"sync"
	"syscall"
	"time"
)

type Client struct {
	bin string

	mu   sync.Mutex
	open map[*connection]struct{}
	idle *connection // Reuse the polling connection without queuing behind long sends.
}

func New(bin string) *Client {
	return &Client{bin: bin, open: make(map[*connection]struct{})}
}

// Close disconnects all viewers and in-flight calls. The core owns the programs.
func (c *Client) Close() {
	c.mu.Lock()
	open := c.open
	c.open, c.idle = nil, nil
	c.mu.Unlock()
	for conn := range open {
		conn.close()
	}
}

type connection struct {
	owner  *Client
	cmd    *exec.Cmd
	in     io.WriteCloser
	out    io.ReadCloser
	stderr strings.Builder
	once   sync.Once
	enc    *json.Encoder
	dec    *json.Decoder
}

var processAttrs *syscall.SysProcAttr

func (c *Client) connect(ctx context.Context, framed bool) (*connection, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.open == nil {
		return nil, io.ErrClosedPipe
	}
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if !framed && c.idle != nil {
		conn := c.idle
		c.idle = nil
		return conn, nil
	}
	cmd := exec.Command(c.bin, "connect")
	conn := &connection{owner: c, cmd: cmd}
	cmd.SysProcAttr = processAttrs
	cmd.Stderr = &conn.stderr
	cmd.WaitDelay = time.Second
	var err error
	if conn.in, err = cmd.StdinPipe(); err != nil {
		return nil, err
	}
	if conn.out, err = cmd.StdoutPipe(); err != nil {
		conn.in.Close()
		return nil, err
	}
	if err = cmd.Start(); err != nil {
		return nil, fmt.Errorf("hc connect: %w", err)
	}
	conn.enc = json.NewEncoder(conn.in)
	conn.dec = json.NewDecoder(conn.out)
	c.open[conn] = struct{}{}
	return conn, nil
}

func (conn *connection) close() {
	conn.shutdown(nil)
}

func (conn *connection) shutdown(stream *Stream) {
	conn.once.Do(func() {
		if stream == nil {
			conn.cmd.Process.Kill()
		} else {
			// Flush pending input before disconnecting, even without an active reader.
			timer := time.AfterFunc(250*time.Millisecond, func() { conn.cmd.Process.Kill() })
			defer timer.Stop()
			stream.frame(detach, nil)
			conn.in.Close()
		}
		conn.cmd.Wait()
		c := conn.owner
		c.mu.Lock()
		delete(c.open, conn)
		c.mu.Unlock()
	})
}

func (conn *connection) failure(ctx context.Context, err error) error {
	conn.close()
	if ctx.Err() != nil {
		return ctx.Err()
	}
	if msg := strings.TrimSpace(conn.stderr.String()); msg != "" {
		return fmt.Errorf("hc connect: %s: %w", msg, err)
	}
	return err
}

type params map[string]any

type request struct {
	Version string `json:"jsonrpc"`
	ID      int    `json:"id"`
	Method  string `json:"method"`
	Params  params `json:"params"`
}

type reply struct {
	ID     int
	Result any
	Error  *struct {
		Message string
		Data    struct{ Kind string }
	}
}

func (r *reply) check(id int) error {
	if e := r.Error; e != nil {
		if e.Data.Kind != "" {
			return fmt.Errorf("%s: %s", e.Data.Kind, e.Message)
		}
		return errors.New(e.Message)
	}
	if r.ID != id || r.Result == nil {
		return errors.New("hc: invalid RPC response")
	}
	return nil
}

func (conn *connection) exchange(req request, result any) error {
	if err := conn.enc.Encode(req); err != nil {
		return err
	}
	r := reply{Result: result}
	if err := conn.dec.Decode(&r); err != nil {
		return err
	}
	return r.check(req.ID)
}

func (c *Client) call(ctx context.Context, method string, p params, result any) error {
	conn, err := c.connect(ctx, false)
	if err != nil {
		return err
	}
	stop := context.AfterFunc(ctx, conn.close)
	err = conn.exchange(request{"2.0", 1, method, p}, result)
	stopped := stop()
	if err != nil {
		return fmt.Errorf("%s: %w", method, conn.failure(ctx, err))
	}
	c.mu.Lock()
	if stopped && c.open != nil && c.idle == nil {
		c.idle = conn
		c.mu.Unlock()
	} else {
		c.mu.Unlock()
		conn.close()
	}
	return nil
}
