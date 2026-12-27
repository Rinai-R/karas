package hc

import (
	"bufio"
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"sync"
)

const (
	data byte = iota
	credit
	detach
	resize

	headerLen = 9 // uint32 channel, byte kind, uint32 length, little endian
)

// Each viewer gets its own connection, so backpressure and cancellation stay local.
type Stream struct {
	conn    *connection
	channel uint32
	stop    func() bool

	readMu    sync.Mutex
	r         *bufio.Reader
	remaining int
	frameSize int

	writeMu sync.Mutex
	w       *bufio.Writer
}

// Display tells herdr-core the viewer's palette and cell geometry for initial queries.
type Display struct {
	FG     string `json:"fg,omitempty"`
	BG     string `json:"bg,omitempty"`
	Cursor string `json:"cursor,omitempty"`
	Cell   []int  `json:"cell,omitempty"`
}

func validSize(cols, rows int) bool {
	return cols > 0 && cols <= math.MaxUint16 && rows > 0 && rows <= math.MaxUint16
}

func (c *Client) Attach(ctx context.Context, id string, cols, rows int, display *Display) (*Stream, error) {
	if !validSize(cols, rows) {
		return nil, fmt.Errorf("hc: invalid size %dx%d", cols, rows)
	}
	conn, err := c.connect(ctx, true)
	if err != nil {
		return nil, err
	}
	s := &Stream{conn: conn, stop: context.AfterFunc(ctx, conn.close)}
	if err := s.attach(id, cols, rows, display); err != nil {
		s.stop()
		return nil, fmt.Errorf("terminal.attach: %w", conn.failure(ctx, err))
	}
	return s, nil
}

func (s *Stream) attach(id string, cols, rows int, display *Display) error {
	var hello struct{ Framed bool }
	err := s.conn.exchange(request{"2.0", 0, "hello", params{"generation": 1, "framed": true}}, &hello)
	if err != nil {
		return err
	}
	if !hello.Framed {
		return errors.New("hc refused framed mode")
	}
	// Consume exactly the line terminator before switching to binary frames.
	s.r = bufio.NewReader(io.MultiReader(s.conn.dec.Buffered(), s.conn.out))
	if _, err := s.r.ReadSlice('\n'); err != nil {
		return err
	}
	s.w = bufio.NewWriter(s.conn.in)
	p := params{"terminal": id, "cols": cols, "rows": rows, "history": 2000}
	if display != nil {
		p["display"] = display
	}
	msg, err := json.Marshal(request{"2.0", 1, "terminal.attach", p})
	if err != nil {
		return err
	}
	if err := s.frame(data, msg); err != nil {
		return err
	}
	ch, kind, size, err := s.header()
	if err != nil {
		return err
	}
	if ch != 0 || kind != data {
		return errors.New("expected attach reply on control channel")
	}
	var result struct{ Channel uint32 }
	r := reply{Result: &result}
	payload := io.LimitReader(s.r, int64(size))
	if err := json.NewDecoder(payload).Decode(&r); err != nil {
		return err
	}
	if err := r.check(1); err != nil {
		return err
	}
	if result.Channel == 0 {
		return errors.New("missing stream channel")
	}
	s.channel = result.Channel
	_, err = io.Copy(io.Discard, payload)
	return err
}

func (s *Stream) header() (uint32, byte, int, error) {
	b, err := s.r.Peek(headerLen)
	if err != nil {
		return 0, 0, 0, err
	}
	ch, kind, n := binary.LittleEndian.Uint32(b), b[4], binary.LittleEndian.Uint32(b[5:])
	s.r.Discard(headerLen)
	return ch, kind, int(n), nil
}

func (s *Stream) Read(p []byte) (int, error) {
	if len(p) == 0 {
		return 0, nil
	}
	s.readMu.Lock()
	defer s.readMu.Unlock()
	for s.remaining == 0 {
		ch, kind, n, err := s.header()
		if err != nil {
			return 0, err
		}
		if ch == s.channel {
			switch kind {
			case detach:
				s.stop()
				s.conn.close()
				return 0, io.EOF
			case data:
				s.frameSize, s.remaining = n, n
				continue
			}
		}
		if _, err := s.r.Discard(n); err != nil {
			return 0, err
		}
	}
	n, err := s.r.Read(p[:min(len(p), s.remaining)])
	s.remaining -= n
	if err == nil && s.remaining == 0 {
		var ack [4]byte
		binary.LittleEndian.PutUint32(ack[:], uint32(s.frameSize))
		err = s.frame(credit, ack[:])
	}
	return n, err
}

func (s *Stream) frame(kind byte, body []byte) error {
	s.writeMu.Lock()
	defer s.writeMu.Unlock()
	h := s.w.AvailableBuffer()
	h = binary.LittleEndian.AppendUint32(h, s.channel)
	h = append(h, kind)
	h = binary.LittleEndian.AppendUint32(h, uint32(len(body)))
	if _, err := s.w.Write(h); err != nil {
		return err
	}
	if _, err := s.w.Write(body); err != nil {
		return err
	}
	return s.w.Flush()
}

func (s *Stream) Write(p []byte) (int, error) {
	written := 0
	for len(p) > 0 {
		n := min(len(p), 32<<10)
		if err := s.frame(data, p[:n]); err != nil {
			return written, err
		}
		written += n
		p = p[n:]
	}
	return written, nil
}

func (s *Stream) Resize(cols, rows int) error {
	if !validSize(cols, rows) {
		return fmt.Errorf("hc: invalid size %dx%d", cols, rows)
	}
	var size [4]byte
	binary.LittleEndian.PutUint16(size[:], uint16(cols))
	binary.LittleEndian.PutUint16(size[2:], uint16(rows))
	return s.frame(resize, size[:])
}

func (s *Stream) Close() error {
	s.stop()
	s.conn.shutdown(s)
	return nil
}
