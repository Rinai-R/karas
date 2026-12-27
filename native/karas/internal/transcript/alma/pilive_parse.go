package alma

import (
	"time"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// Adapted from Alma pilive_parse.go. Both paths use Pi and its stable block IDs.
func ParsePiLive(ts int64, content any) *Decoder {
	d := NewDecoder(nil)
	if ts <= 0 || ts > 1<<53-1 {
		return d
	}
	message := obj("role", "assistant", "timestamp", float64(ts), "content", content)
	line := jsonx.NewObject()
	line.Set("type", "message")
	line.Set("timestamp", time.UnixMilli(ts).UTC().Format(time.RFC3339Nano))
	line.Set("message", message)
	d.Pi(line)
	return d
}
