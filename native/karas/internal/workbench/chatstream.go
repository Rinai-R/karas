package workbench

// Adapted from yetone/alma server-go/internal/herdr/chatstream.go. MyGo and
// the paired transports deliver the frames without opening a listening port.
import (
	"context"
	"encoding/json"
	"errors"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"time"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
	"github.com/Rinai-R/karas/native/karas/internal/transcript"
	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma"
	"github.com/google/uuid"
)

const (
	streamPollMS = 350
	chatTickMS   = 10_000
)

type ChatFrame struct {
	Type    string               `json:"type"`
	Session string               `json:"session"`
	Start   int64                `json:"start,omitempty"`
	End     int64                `json:"end"`
	Items   []transcript.Message `json:"items,omitempty"`
	Remove  []string             `json:"remove,omitempty"`
	Meta    *alma.Meta           `json:"settings"`
	Ask     *transcript.Question `json:"ask"`
	Issue   string               `json:"issue,omitempty"`
	Status  string               `json:"status,omitempty"`
	Live    bool                 `json:"live"`
}

type chatStream struct {
	host     *Host
	pane     string
	local    bool
	previous *transcript.Page
	last     ChatFrame
	lastSent time.Time
	miss     time.Time
}

func (h *Host) chatSource(ctx context.Context, s Session) (*transcript.Page, hc.Terminal, string, error) {
	t, _ := h.terminal(ctx, s)
	ws := h.snapshot().workspace(s.Workspace)
	if ws == nil {
		return nil, t, "", errors.New("unknown workspace")
	}
	dir := filepath.Join(h.dir, "uploads", uuid.NewSHA1(uuid.NameSpaceURL, []byte(ws.Path)).String())
	var page *transcript.Page
	var err error
	if s.Imported && t.State == "live" {
		page, err = transcript.ReadRunning(ctx, agentBins[externalAgent(t)], terminalFolder(t), foregroundPID(t))
	} else if s.ResumeFile != "" && s.Agent == "omp" {
		page, err = transcript.ReadSavedOMP(s.ResumeFile, ws.Path, strings.TrimPrefix(s.HistoryID, pastPrefix), s.Source)
	} else if s.Source != "" {
		page, err = transcript.Read(s.Source, agentBins[s.Agent], ws.Path, s.Created)
	}
	return page, t, dir, err
}

func displayUploads(items []transcript.Message, dir string) []transcript.Message {
	copied := false
	for i, m := range items {
		if m.Kind != "user" || !strings.Contains(m.Text, dir) {
			continue
		}
		if text, images := alma.UploadImages(m.Text, dir); len(images) > 0 {
			if !copied {
				items = slices.Clone(items)
				copied = true
			}
			items[i].Text = text
			items[i].Images = slices.Concat(m.Images, images)
		}
	}
	return items
}

func (h *Host) chatResource(ctx context.Context, s Session, method string, a args) (any, error) {
	page, _, dir, err := h.chatSource(ctx, s)
	if err != nil {
		return nil, err
	}
	switch method {
	case "chat.turns":
		if page == nil || page.Session != a.Version {
			return nil, errors.New("conversation changed")
		}
		return page.Turns, nil
	case "chat.image":
		if strings.HasPrefix(a.Data, "upload:") {
			return alma.UploadDataURL(dir, a.Data)
		}
		return page.Image(a.Offset, a.Data)
	case "chat.agent":
		return page.Subagent(a.Version, a.Data, a.Name)
	default:
		older, err := page.Older(a.Version, a.Offset)
		if err != nil {
			return nil, err
		}
		older.Messages = displayUploads(older.Messages, dir)
		return older, nil
	}
}

// A tool result replaces the call by ID. Older items sliding out of the
// bounded reader are still part of history and must remain on the client.
func changedItems(prev, next *transcript.Page) (items []transcript.Message, remove []string) {
	a, b := prev.Messages, next.Messages
	if len(a) == len(b) && (len(a) == 0 || &a[0] == &b[0]) {
		return nil, nil
	}
	known := make(map[string]int, len(a))
	for i := range a {
		known[a[i].Key()] = i
	}
	for i := range b {
		m := &b[i]
		key := m.Key()
		if j, exists := known[key]; exists {
			delete(known, key)
			if reflect.DeepEqual(&a[j], m) {
				continue
			}
		}
		items = append(items, *m)
	}
	for key, i := range known {
		if a[i].Streaming || next.Start == 0 || a[i].Offset >= next.Start {
			remove = append(remove, key)
		}
	}
	return items, remove
}

func (c *chatStream) tickNative(ctx context.Context, send func(ChatFrame) error) error {
	s := c.host.snapshot().find(c.pane)
	if s == nil || s.LocalOnly && !c.local {
		return errors.New("unknown session")
	}
	page, t, dir, err := c.host.chatSource(ctx, *s)
	frame := ChatFrame{Type: "items", Live: t.State == "live", Status: t.Status}
	if err != nil {
		frame.Issue = err.Error()
	}
	if page == nil {
		// Like Alma's chatKeepsThrough, tolerate momentary misses while a
		// live CLI is switching files. Don't carry messages to a new session.
		if c.previous != nil && frame.Live {
			if c.miss.IsZero() {
				c.miss = time.Now()
			}
			if time.Since(c.miss) < 10*time.Second {
				page = c.previous
			}
		}
		if page == nil {
			page = &transcript.Page{}
		}
	} else {
		c.miss = time.Time{}
	}
	if frame.Live && t.Status != "working" {
		resolved := *s
		if s.Imported {
			resolved.Agent = externalAgent(t)
		}
		frame.Ask, _, _ = c.host.prompt(ctx, resolved)
	}
	frame.Session, frame.End, frame.Meta = page.Session, page.End, page.Meta
	if c.previous == nil || c.previous.Session != page.Session || page.End < c.previous.End {
		frame.Type = "session_changed"
		latest := page.Latest()
		frame.Start, frame.Items = latest.Start, latest.Messages
	} else {
		frame.Items, frame.Remove = changedItems(c.previous, page)
		if len(frame.Items) == 0 && len(frame.Remove) == 0 && frame.Live == c.last.Live && frame.Status == c.last.Status && frame.Issue == c.last.Issue && reflect.DeepEqual(frame.Meta, c.last.Meta) && reflect.DeepEqual(frame.Ask, c.last.Ask) {
			c.previous = page
			if time.Since(c.lastSent) < chatTickMS*time.Millisecond {
				return nil
			}
			frame.Type = "tick"
		}
	}
	c.previous = page
	frame.Items = displayUploads(frame.Items, dir)
	out := frame
	frame.Items, frame.Remove = nil, nil
	c.last, c.lastSent = frame, time.Now()
	return send(out)
}

// FollowChatNative streams typed ChatFrame values directly to the native UI
// without intermediate JSON encoding or decoding.
func (h *Host) FollowChatNative(ctx context.Context, id string, send func(ChatFrame) error) error {
	c := chatStream{host: h, pane: id, local: true}
	if err := c.tickNative(ctx, send); err != nil {
		return err
	}
	t := time.NewTicker(streamPollMS * time.Millisecond)
	defer t.Stop()
	for {
		select {
		case <-h.ctx.Done():
			return nil
		case <-ctx.Done():
			return nil
		case <-t.C:
		}
		if err := c.tickNative(ctx, send); err != nil {
			return err
		}
	}
}

// ServeChat follows a pane until its viewer leaves, including periods in
// which an agent has started but has not yet created its first record.
func (h *Host) ServeChat(ctx context.Context, id string, local bool, send func([]byte) error) error {
	c := chatStream{host: h, pane: id, local: local}
	emit := func(frame ChatFrame) error {
		data, err := json.Marshal(frame)
		if err != nil {
			return err
		}
		return send(data)
	}
	if err := c.tickNative(ctx, emit); err != nil {
		return err
	}
	t := time.NewTicker(streamPollMS * time.Millisecond)
	defer t.Stop()
	for {
		select {
		case <-h.ctx.Done():
			return nil
		case <-ctx.Done():
			return nil
		case <-t.C:
		}
		if err := c.tickNative(ctx, emit); err != nil {
			return err
		}
	}
}
