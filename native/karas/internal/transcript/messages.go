package transcript

import (
	"regexp"
	"strings"
	"unicode/utf8"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma"
	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

type Message struct {
	ID         string            `json:"id,omitempty"`
	Kind       string            `json:"kind"`
	Text       string            `json:"text"`
	NoticeCode string            `json:"noticeCode,omitempty"`
	Time       string            `json:"time,omitempty"`
	From       string            `json:"from,omitempty"`
	Summary    string            `json:"summary,omitempty"`
	Command    string            `json:"command,omitempty"`
	Queued     bool              `json:"queued,omitempty"`
	Streaming  bool              `json:"streaming,omitempty"`
	Offset     int64             `json:"offset,omitempty"`
	Images     []alma.Image      `json:"images,omitempty"`
	Display    *Card             `json:"display,omitempty"`
	Steps      *Steps            `json:"steps,omitempty"`
	Tool       *jsonx.Object     `json:"tool,omitempty"`
	Event      *alma.NoticeEvent `json:"event,omitempty"`
}

func str(v any) string {
	s, _ := v.(string)
	return s
}

var ansi = regexp.MustCompile(`\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\))`)

func clean(s string, limit int) string {
	if strings.Contains(s, "\x1b") {
		s = ansi.ReplaceAllString(s, "")
	}
	s = strings.TrimSpace(s)
	if len(s) <= limit {
		return s
	}
	for !utf8.RuneStart(s[limit]) {
		limit--
	}
	return s[:limit] + "\n…"
}

// Keep the latest waiting notice for each job, as in Alma's SupersededNotices.
// Only the decoder mutates tool calls. Published snapshots stay immutable.
func snapshot(decoder *alma.Decoder) []Message {
	items := decoder.Items()
	messages := make([]Message, len(items))
	var seen map[string]bool
	start := len(items)
	for i := len(items) - 1; i >= 0; i-- {
		it := items[i]
		text := it.Text
		if it.Kind == "user" {
			text = hdcDisplayQueued(text)
			if text == "" && len(it.Images) == 0 {
				continue
			}
		}
		m := Message{ID: it.ID, Kind: it.Kind, Time: it.Time, Text: clean(text, 64<<10),
			From: it.From, Summary: it.Summary, Command: it.Command, Queued: it.Queued, Offset: it.Offset, Images: it.Images}
		if it.Kind == "notice" && it.Command == "" {
			if m.Text == "Interrupted" {
				m.NoticeCode = "interrupted"
			}
			m.Event = alma.ParseNoticeEvent(m.Text)
			if ev := m.Event; ev != nil {
				key := ev.Subject + "\x00" + ev.Name
				if seen[key] && ev.State == "waiting" {
					continue
				}
				if seen == nil {
					seen = make(map[string]bool)
				}
				seen[key] = true
			}
		}
		if it.Tool != nil {
			m.Tool = it.Tool.JS()
			if result := str(m.Tool.Val("result")); strings.Contains(result, "\x1b") {
				m.Tool.Set("result", ansi.ReplaceAllString(result, ""))
			}
			m.Display = hdcToolCard(m.Tool)
		}
		start--
		messages[start] = m
	}
	hdcStepGroups(messages[start:])
	return messages[start:]
}
