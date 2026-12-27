package workbench

import (
	"context"
	"encoding/json"
	"errors"
	"regexp"
	"strings"
	"sync"

	"github.com/Rinai-R/karas/native/karas/internal/transcript"
)

// A form is independent of its values. Standalone buttons share one unnamed choice.
type openUIAction struct {
	message string
	line    int
	form    string
}

type openUIKey struct {
	pane, version string
	offset        int64
	openUIAction
}

type openUICards struct {
	mu     sync.Mutex
	next   int
	recent [256]struct {
		key    openUIKey
		result string
	}
}

// Serialize the live checks and send. An interrupted terminal.send may already have delivered the input.
func (c *openUICards) once(key openUIKey, submit func() (string, error)) (string, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	for i := range c.recent {
		if c.recent[i].key == key {
			return c.recent[i].result, nil
		}
	}
	result, err := submit()
	if result == "submitted" {
		record := &c.recent[c.next]
		record.key, record.result = key, "already_submitted"
		c.next = (c.next + 1) % len(c.recent)
		if err != nil {
			record.result = "unknown"
			return "unknown", err
		}
	}
	return result, err
}

func openUIResponse(text string) (openUIAction, bool) {
	if len(text) > 8192 || !strings.HasPrefix(text, "OpenUI {") || strings.ContainsAny(text, "\r\n\t\x00\x1b") {
		return openUIAction{}, false
	}
	var data struct {
		Type, MessageID, Label string
		Form                   *string
		BlockLine              int
		Values                 map[string]any
	}
	if json.Unmarshal([]byte(text[len("OpenUI "):]), &data) != nil || data.Type != "openui.submit" ||
		data.MessageID == "" || data.BlockLine < 1 || data.Label == "" || data.Values == nil ||
		(data.Form != nil && strings.TrimSpace(*data.Form) == "") {
		return openUIAction{}, false
	}
	for _, v := range data.Values {
		switch v.(type) {
		case string, bool:
		default:
			return openUIAction{}, false
		}
	}
	action := openUIAction{message: data.MessageID, line: data.BlockLine}
	if data.Form != nil {
		action.form = *data.Form
	}
	return action, true
}

var openUIFence = regexp.MustCompile("(?i)^[ \\t>+*0-9.)-]*(`{3,}|~{3,})[ \\t]*openui(?:[ \\t]|$)")

// Markdown-it reports the one-based opening line and removes container indentation from the body.
func matchesOpenUI(text string, line int, source string) bool {
	text = strings.ReplaceAll(strings.ReplaceAll(text, "\r\n", "\n"), "\r", "\n")
	for ; line > 1; line-- {
		var ok bool
		if _, text, ok = strings.Cut(text, "\n"); !ok {
			return false
		}
	}
	opener, text, _ := strings.Cut(text, "\n")
	match := openUIFence.FindStringSubmatch(opener)
	if match == nil || !strings.HasSuffix(source, "\n") || strings.TrimSpace(source) == "" {
		return false
	}
	for want := range strings.Lines(source) {
		var got string
		got, text, _ = strings.Cut(text, "\n")
		if strings.TrimLeft(got, " \t>") != strings.TrimLeft(strings.TrimSuffix(want, "\n"), " \t") {
			return false
		}
	}
	closer, _, _ := strings.Cut(text, "\n")
	closer = strings.TrimSpace(strings.TrimLeft(closer, " \t>"))
	return strings.HasPrefix(closer, match[1]) && strings.Trim(closer, match[1][:1]) == ""
}

func (key openUIKey) check(ctx context.Context, page *transcript.Page, source string) string {
	streaming := false
	for remaining := 16; remaining > 0; remaining-- {
		for i := len(page.Messages) - 1; i >= 0; i-- {
			m := &page.Messages[i]
			streaming = streaming || m.Streaming
			if m.Kind == "user" {
				if action, ok := openUIResponse(m.Text); ok && action == key.openUIAction {
					return "already_submitted"
				}
			}
			if m.Kind == "assistant" && m.Offset == key.offset && m.ID == key.message {
				if streaming {
					return "busy"
				}
				if matchesOpenUI(m.Text, key.line, source) {
					return ""
				}
				return "stale"
			}
		}
		if remaining == 1 || page.Start <= key.offset || ctx.Err() != nil {
			break
		}
		older, err := page.Older(key.version, page.Start)
		if err != nil || older.Start >= page.Start {
			break
		}
		page = older
	}
	return "stale"
}

func (h *Host) submitOpenUI(ctx context.Context, s Session, a args, local bool) (string, error) {
	action, ok := openUIResponse(a.Text)
	if !ok || a.Offset < 0 || a.Version == "" || a.Source == "" || len(a.Source) > 64<<10 {
		return "", errors.New("invalid OpenUI response")
	}
	if s.Archived || a.Created != s.Created {
		return "stale", nil
	}
	key := openUIKey{s.ID, a.Version, a.Offset, action}
	active := func(page *transcript.Page) bool {
		return page != nil && page.Session == a.Version && (s.ResumeFile == "" || page.ResumeActive)
	}
	return h.cards.once(key, func() (string, error) {
		q, _, promptErr := h.prompt(ctx, s)
		page, t, _, err := h.chatSource(ctx, s)
		if err != nil || t.State != "live" || !active(page) {
			return "stale", nil
		}
		if result := key.check(ctx, page, a.Source); result != "" {
			return result, nil
		}
		// Reading older pages can outlast a terminal or OMP session switch.
		if page.Start > key.offset {
			q, _, promptErr = h.prompt(ctx, s)
			latest, live, _, err := h.chatSource(ctx, s)
			if err != nil || live.State != "live" || !active(latest) || latest.End != page.End {
				return "stale", nil
			}
			if n := len(latest.Messages); n > 0 && latest.Messages[n-1].Streaming {
				return "busy", nil
			}
			t = live
		}
		if promptErr != nil || q != nil || t.Status == "blocked" || t.Status == "working" {
			return "busy", nil
		}
		h.mu.RLock()
		defer h.mu.RUnlock()
		current := h.profile.find(s.ID)
		if current == nil || current.Archived || current.LocalOnly && !local || !matches(t, *current) {
			return "stale", nil
		}
		return "submitted", h.core.Send(ctx, t.ID, a.Text)
	})
}
