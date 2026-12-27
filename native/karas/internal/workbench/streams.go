package workbench

import (
	"context"
	"encoding/base64"
	"errors"
	"io"
	"sync"
	"time"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
	"github.com/google/uuid"
)

// A cursor makes a repeated read idempotent if a network response was lost.
type stream struct {
	id, session     string
	remote          bool
	requested, size dimensions
	pty             *hc.Stream
	stop            context.CancelFunc
	timer           *time.Timer
	chunks          chan []byte
	mu              sync.Mutex
	seq             int64
	last            []byte
}

type dimensions struct {
	Cols int `json:"cols"`
	Rows int `json:"rows"`
}

type frame struct {
	dimensions
	Seq  int64  `json:"seq"`
	Data []byte `json:"data"`
	EOF  bool   `json:"eof"`
}

// A PTY has one grid. Fit it to every attached viewer and restore space on detach.
func (h *Host) fitLocked(session string) {
	size := dimensions{600, 300}
	for _, v := range h.streams {
		if v.session == session {
			size.Cols = min(size.Cols, v.requested.Cols)
			size.Rows = min(size.Rows, v.requested.Rows)
		}
	}
	for _, v := range h.streams {
		if v.session != session || v.size == size {
			continue
		}
		if err := v.pty.Resize(size.Cols, size.Rows); err != nil {
			v.stop()
			continue
		}
		v.size = size
	}
}

func (h *Host) attach(ctx context.Context, session Session, a args, local bool) (any, error) {
	streamCtx, cancel := context.WithCancel(h.ctx)
	stop := context.AfterFunc(ctx, cancel)
	pty, err := h.core.Attach(streamCtx, session.Terminal, a.Cols, a.Rows, a.Display)
	if !stop() || err != nil {
		cancel()
		if err != nil {
			return nil, err
		}
		return nil, ctx.Err()
	}
	s := &stream{id: uuid.NewString(), session: session.ID, remote: !local, pty: pty, stop: cancel, chunks: make(chan []byte, 8)}
	s.requested = dimensions{a.Cols, a.Rows}
	h.streamMu.Lock()
	if len(h.streams) >= 64 || h.ctx.Err() != nil {
		h.streamMu.Unlock()
		cancel()
		pty.Close()
		return nil, errors.New("terminal stream limit reached")
	}
	h.streams[s.id] = s
	h.fitLocked(session.ID)
	size := s.size
	s.timer = time.AfterFunc(45*time.Second, func() { h.closeStream(s.id) })
	h.streamMu.Unlock()
	go func() {
		defer close(s.chunks)
		var buf [16384]byte
		for {
			n, err := pty.Read(buf[:])
			if n > 0 {
				select {
				case s.chunks <- append([]byte(nil), buf[:n]...):
				case <-streamCtx.Done():
					return
				}
			}
			if err != nil {
				return
			}
		}
	}()
	return struct {
		dimensions
		Stream string `json:"stream"`
	}{size, s.id}, nil
}
func (h *Host) closeStream(id string) {
	h.streamMu.Lock()
	s := h.streams[id]
	if s != nil {
		delete(h.streams, id)
		h.fitLocked(s.session)
	}
	h.streamMu.Unlock()
	if s != nil {
		s.timer.Stop()
		s.stop()
		s.pty.Close()
	}
}
func (h *Host) dropStreams(match func(*stream) bool) {
	var ids []string
	h.streamMu.Lock()
	for id, s := range h.streams {
		if match(s) {
			ids = append(ids, id)
		}
	}
	h.streamMu.Unlock()
	for _, id := range ids {
		h.closeStream(id)
	}
}
func (h *Host) streamCall(ctx context.Context, method string, a args, local bool) (any, error) {
	h.streamMu.Lock()
	s := h.streams[a.Stream]
	if s != nil && s.remote != local {
		s.timer.Reset(45 * time.Second)
		if method == "term.resize" {
			s.requested = dimensions{a.Cols, a.Rows}
			h.fitLocked(s.session)
		}
	} else {
		s = nil
	}
	h.streamMu.Unlock()
	if s == nil {
		if method == "term.close" {
			return true, nil
		}
		return nil, errors.New("terminal detached")
	}
	switch method {
	case "term.close":
		h.closeStream(s.id)
		return true, nil
	case "term.resize":
		return true, nil
	case "term.write":
		b, err := base64.StdEncoding.DecodeString(a.Data)
		if err != nil || len(b) > 1024*1024 {
			return nil, errors.New("invalid terminal input")
		}
		n, err := s.pty.Write(b)
		if err == nil && n != len(b) {
			err = io.ErrShortWrite
		}
		return n, err
	case "term.read":
		s.mu.Lock()
		defer s.mu.Unlock()
		reply := func(data []byte, eof bool) frame {
			h.streamMu.Lock()
			size := s.size
			h.streamMu.Unlock()
			return frame{size, s.seq, data, eof}
		}
		if a.Seq < s.seq {
			return reply(s.last, false), nil
		}
		if a.Seq != s.seq {
			return nil, errors.New("invalid stream cursor")
		}
		select {
		case <-ctx.Done():
			return nil, ctx.Err()
		case <-time.After(4 * time.Second):
			return reply(nil, false), nil
		case buf, ok := <-s.chunks:
			if !ok {
				return reply(nil, true), nil
			}
			for len(buf) < 32768 && len(s.chunks) > 0 {
				buf = append(buf, (<-s.chunks)...)
			}
			s.last = buf
			s.seq++
			return reply(s.last, false), nil
		}
	}
	return nil, errors.New("unknown terminal operation")
}
