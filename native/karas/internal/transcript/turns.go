package transcript

import (
	"encoding/json"
	"strings"
)

// Like Alma's chat/turns, retain a short title when the decoder evicts a turn.
type Turn struct {
	ID     string `json:"id"`
	Offset int64  `json:"offset"`
	Text   string `json:"text"`
}

func turnTitle(text string) string {
	text = hdcDisplayQueued(text)
	if strings.HasPrefix(text, "OpenUI {") && len(text) <= 8192 {
		var receipt struct{ Type, Label string }
		if json.Unmarshal([]byte(text[7:]), &receipt) == nil && receipt.Type == "openui.submit" && receipt.Label != "" {
			text = receipt.Label
		}
	}
	n := 0
	for i := range text {
		if n == 400 {
			return clean(text[:i], i) + "…"
		}
		n++
	}
	return clean(text, len(text))
}

func (r *reader) indexTurn() {
	items := r.decoder.Items()
	start := len(items)
	for start > 0 && items[start-1].Offset == r.lineOffset {
		start--
	}
	for _, it := range items[start:] {
		if it.Kind != "user" || it.Queued {
			continue
		}
		text := turnTitle(it.Text)
		if text == "" {
			if len(it.Images) == 0 {
				continue
			}
			text = "Image"
		}
		r.turns = append(r.turns, Turn{ID: it.ID, Offset: it.Offset, Text: text})
	}
}
