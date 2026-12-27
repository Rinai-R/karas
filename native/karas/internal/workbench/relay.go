package workbench

import (
	"bufio"
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"sync"
	"time"
)

type relayConfig struct {
	Provider string `json:"provider"`
	URL      string `json:"url"`
	Enabled  bool   `json:"enabled"`
}
type relayPacket struct {
	ID     uint64          `json:"id,omitempty"`
	RPC    uint64          `json:"rpc,omitempty"`
	Method string          `json:"method,omitempty"`
	Params json.RawMessage `json:"params,omitempty"`
	Value  json.RawMessage `json:"value,omitempty"`
	More   bool            `json:"more,omitempty"`
	Error  string          `json:"error,omitempty"`
}
type relayProcess struct {
	ctx     context.Context
	cancel  context.CancelFunc
	mu      sync.Mutex
	writer  *json.Encoder
	in      io.WriteCloser
	replies chan relayPacket
	exited  chan struct{}
	chats   sync.Map // request ID -> context.CancelFunc
}

func (p *relayProcess) send(pkt relayPacket) error {
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.writer.Encode(pkt)
}

func (p *relayProcess) follow(h *Host, pkt relayPacket) {
	ctx, cancel := context.WithCancel(p.ctx)
	p.chats.Store(pkt.RPC, cancel)
	go func() {
		defer cancel()
		defer p.chats.Delete(pkt.RPC)
		var a args
		err := json.Unmarshal(pkt.Params, &a)
		if err == nil {
			err = h.ServeChat(ctx, a.ID, false, func(data []byte) error {
				return p.send(relayPacket{RPC: pkt.RPC, Value: data, More: true})
			})
		}
		if ctx.Err() == nil {
			reply := relayPacket{RPC: pkt.RPC}
			if err != nil {
				reply.Error = err.Error()
			}
			_ = p.send(reply)
		}
	}()
}

func (p *relayProcess) dispatch(h *Host, pkt relayPacket) {
	if p.ctx.Err() != nil {
		return
	}
	result, err := h.Call(p.ctx, pkt.Method, pkt.Params, false)
	reply := relayPacket{RPC: pkt.RPC}
	if err == nil {
		reply.Value, err = json.Marshal(result)
	}
	if err != nil {
		reply.Error = err.Error()
	}
	if p.ctx.Err() == nil {
		_ = p.send(reply)
	}
}

type relays struct {
	mu      sync.Mutex
	h       *Host
	config  relayConfig
	program []byte
	proc    *relayProcess
	serial  uint64
}

func newRelays(h *Host, program []byte) *relays {
	r := &relays{h: h, program: program, config: relayConfig{Provider: "dsh", URL: "https://dsh.r2049.cn"}}
	if b, err := os.ReadFile(filepath.Join(h.dir, "remote.json")); err == nil {
		var cfg relayConfig
		if json.Unmarshal(b, &cfg) == nil && cfg.validate() == nil {
			r.config = cfg
		}
	}
	if r.config.Enabled {
		go func() { _, _ = r.call(h.ctx, "status", nil) }()
	}
	return r
}
func (c relayConfig) validate() error {
	if c.Provider != "dsh" && c.Provider != "alma" {
		return errors.New("unknown relay provider")
	}
	u, err := url.Parse(c.URL)
	if err != nil || u.Hostname() == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" || u.Path != "" && u.Path != "/" {
		return errors.New("a relay origin is required")
	}
	if u.Scheme != "https" && !(u.Scheme == "http" && (u.Hostname() == "localhost" || u.Hostname() == "127.0.0.1" || u.Hostname() == "::1")) {
		return errors.New("remote relay requires HTTPS")
	}
	return nil
}
func (r *relays) launch() error {
	bin, err := exec.LookPath("node")
	if err != nil {
		return errors.New("remote access requires Node.js 22 or newer")
	}
	dir := filepath.Join(r.h.dir, "connections")
	if err := os.MkdirAll(dir, 0700); err != nil {
		return err
	}
	file := filepath.Join(dir, "relay.mjs")
	if err := writePrivate(file, r.program); err != nil {
		return err
	}
	ctx, cancel := context.WithCancel(r.h.ctx)
	cmd := exec.CommandContext(ctx, bin, file)
	cmd.Dir = dir
	input, err := cmd.StdinPipe()
	if err != nil {
		cancel()
		return err
	}
	output, err := cmd.StdoutPipe()
	if err != nil {
		cancel()
		return err
	}
	cmd.Stderr = os.Stderr
	if err = cmd.Start(); err != nil {
		cancel()
		return err
	}
	p := &relayProcess{ctx: ctx, cancel: cancel, in: input, writer: json.NewEncoder(input), replies: make(chan relayPacket, 8), exited: make(chan struct{})}
	r.proc = p
	go func() {
		defer close(p.exited)
		defer p.cancel()
		scan := bufio.NewScanner(output)
		scan.Buffer(nil, 16<<20)
		for scan.Scan() {
			var pkt relayPacket
			if json.Unmarshal(scan.Bytes(), &pkt) != nil {
				continue
			}
			if pkt.RPC != 0 {
				switch pkt.Method {
				case "chat.follow":
					p.follow(r.h, pkt)
				case "chat.cancel":
					if stop, ok := p.chats.LoadAndDelete(pkt.RPC); ok {
						stop.(context.CancelFunc)()
					}
				default:
					go p.dispatch(r.h, pkt)
				}
			} else if pkt.ID != 0 {
				select {
				case p.replies <- pkt:
				case <-ctx.Done():
				}
			}
		}
		cancel()
		_ = cmd.Wait()
	}()
	return nil
}
func (r *relays) stop() {
	if r.proc == nil {
		return
	}
	p := r.proc
	r.proc = nil
	p.in.Close()
	select {
	case <-p.exited:
	case <-time.After(1500 * time.Millisecond):
		p.cancel()
	}
	r.h.dropStreams(func(s *stream) bool { return s.remote })
}
func (r *relays) close() { r.mu.Lock(); defer r.mu.Unlock(); r.stop() }
func (r *relays) control(ctx context.Context, method string, raw json.RawMessage) (json.RawMessage, error) {
	r.serial++
	p := r.proc
	if err := p.send(relayPacket{ID: r.serial, Method: method, Params: raw}); err != nil {
		return nil, err
	}
	for {
		select {
		case <-p.exited:
			return nil, errors.New("relay process stopped")
		case <-ctx.Done():
			return nil, ctx.Err()
		case reply := <-p.replies:
			if reply.ID != r.serial {
				continue
			}
			if reply.Error != "" {
				return nil, errors.New(reply.Error)
			}
			return reply.Value, nil
		}
	}
}
func (r *relays) call(ctx context.Context, method string, raw json.RawMessage) (any, error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	ctx, cancel := context.WithTimeout(ctx, 30*time.Second)
	defer cancel()
	if method == "configure" {
		var next relayConfig
		if err := json.Unmarshal(raw, &next); err != nil {
			return nil, err
		}
		if err := next.validate(); err != nil {
			return nil, err
		}
		if next != r.config {
			b, _ := json.Marshal(next)
			if err := writePrivate(filepath.Join(r.h.dir, "remote.json"), b); err != nil {
				return nil, err
			}
			r.stop()
			r.config = next
		}
		method = "status"
	}
	status := map[string]any{"config": r.config, "devices": []any{}, "name": r.h.name}
	if !r.config.Enabled {
		if method == "status" {
			return status, nil
		}
		return nil, errors.New("enable remote access first")
	}
	if r.proc != nil && r.proc.ctx.Err() != nil {
		r.stop()
	}
	var reply json.RawMessage
	var err error
	if r.proc == nil {
		dir := filepath.Join(r.h.dir, "connections", fmt.Sprintf("%s-%x", r.config.Provider, sha256.Sum256([]byte(r.config.URL))))
		if err = os.MkdirAll(dir, 0700); err != nil {
			return nil, err
		}
		token := ""
		if r.config.Provider == "alma" && r.config.URL == "https://relay.alma.now" {
			token = os.Getenv("KARAS_ALMA_TOKEN")
		}
		if r.config.Provider == "dsh" && r.config.URL == os.Getenv("KARAS_DSH_ORIGIN") {
			token = os.Getenv("KARAS_DSH_TOKEN")
		}
		start, _ := json.Marshal(map[string]string{"url": r.config.URL, "dir": dir, "provider": r.config.Provider, "token": token})
		if err = r.launch(); err == nil {
			reply, err = r.control(ctx, "start", start)
		}
		if err != nil {
			r.stop()
		}
	}
	if err == nil && (method != "status" || len(reply) == 0) {
		reply, err = r.control(ctx, method, raw)
	}
	if err != nil {
		if method == "status" {
			status["error"] = err.Error()
			return status, nil
		}
		return nil, err
	}
	if method == "revoke" {
		r.h.dropStreams(func(s *stream) bool { return s.remote })
	}
	if err = json.Unmarshal(reply, &status); err != nil {
		return nil, err
	}
	return status, nil
}
