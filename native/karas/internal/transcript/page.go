package transcript

import (
	"slices"
	"time"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma"
	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

const pageSize = 120

// Page is an immutable view of a verified source. Session changes on file replacement.
type Page struct {
	Session      string     `json:"session"`
	Start        int64      `json:"start"`
	End          int64      `json:"end"`
	Next         int64      `json:"next,omitempty"`
	Messages     []Message  `json:"items"`
	Meta         *alma.Meta `json:"settings,omitempty"`
	Turns        []Turn     `json:"turns,omitempty"`
	ResumeActive bool       `json:"-"`
	reader       *reader
}

func (r *reader) page(live liveState) *Page {
	if r.agent == "claude" && time.Since(r.lastCheck) >= 2100*time.Millisecond {
		r.lastCheck = time.Now()
		if alma.SettleBackgroundSubagents(r.file, r.decoder.Items(), r.lastCheck) {
			r.messages = snapshot(r.decoder)
		}
	}
	p := &Page{Session: r.session, End: r.offset, Messages: r.messages, Meta: r.metadata.Snapshot(), reader: r}
	p.Turns = r.turns
	var changed bool
	for _, raw := range live.Shell {
		v, err := jsonx.Parse(raw)
		e, ok := jsonx.AsObject(v)
		if err != nil || !ok {
			continue
		}
		if it := r.decoder.LiveShell(e); it != nil {
			for i := len(p.Messages) - 1; i >= 0; i-- {
				if p.Messages[i].ID == it.ID && p.Messages[i].Offset == it.Offset {
					if !changed {
						p.Messages = slices.Clone(p.Messages)
						changed = true
					}
					p.Messages[i].Tool = it.Tool.JS()
					break
				}
			}
		}
	}
	if pending := live.Pending; pending != nil && pending.Timestamp > r.assistant {
		content, _ := jsonx.Parse(pending.Content)
		if content == nil {
			content = pending.Text
		}
		items := snapshot(alma.ParsePiLive(pending.Timestamp, content))
		if len(items) > 0 {
			for i := range items {
				items[i].Streaming = true
			}
			p.Messages = append(p.Messages[:len(p.Messages):len(p.Messages)], items...)
			changed = true
		}
	}
	if changed {
		hdcStepGroups(p.Messages)
	}
	if len(p.Messages) >= alma.Limit {
		p.Start = p.Messages[0].Offset
	}
	return p
}

// Latest starts on a complete record. The decoder keeps the rest of the tail
// for calls whose results arrive after a client has loaded earlier pages.
func (p *Page) Latest() *Page {
	if p == nil || p.reader == nil || len(p.Messages) <= pageSize {
		return p
	}
	start := len(p.Messages) - pageSize
	for start > 0 && p.Messages[start-1].Offset == p.Messages[start].Offset {
		start--
	}
	if start == 0 {
		return p
	}
	view := *p
	view.Messages = p.Messages[start:]
	view.Start = view.Messages[0].Offset
	if hdcStepHead(&view.Messages[0]) && view.Messages[0].Steps == nil {
		view.Messages = slices.Clone(view.Messages)
		hdcStepGroups(view.Messages)
	}
	return &view
}

func (p *Page) Older(session string, before int64) (*Page, error) {
	if p == nil || p.reader == nil || session != p.Session || before <= 0 {
		return nil, errHistoryOffset
	}
	r := p.reader
	r.mu.Lock()
	defer r.mu.Unlock()
	if session != r.session {
		return nil, errHistoryOffset
	}
	messages, start, err := r.history(before, pageSize)
	if err != nil {
		return nil, err
	}
	return &Page{Session: session, Start: start, End: before, Messages: messages}, nil
}

func (p *Page) Image(offset int64, id string) (string, error) {
	if p == nil || p.reader == nil {
		return "", errHistoryOffset
	}
	r := p.reader
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.session != p.Session {
		return "", errHistoryOffset
	}
	return r.historyImage(offset, id)
}
