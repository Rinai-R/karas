package alma

import (
	"crypto/sha1"
	"encoding/hex"
	"slices"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// Adapted from yetone/alma server-go/internal/herdrtranscript/queue.go.
type QueuedMessage struct {
	ID   string `json:"id"`
	Text string `json:"text"`
}

func (m *Metadata) observeQueue(e *jsonx.Object) {
	content, _ := e.Val("content").(string)
	switch e.Val("operation") {
	case "enqueue":
		// Alma dequeues the first human message before any machine message,
		// so machine entries never affect the visible queue.
		if truthy(e.Val("isMeta")) || isMachineMessage(content) {
			return
		}
		item := userItem("", "", content, nil)
		if item == nil || item.Kind != "user" {
			return
		}
		text := metadataText(item.Text)
		if text == "" {
			return
		}
		timestamp, _ := e.Val("timestamp").(string)
		h := sha1.New()
		h.Write([]byte(timestamp))
		h.Write([]byte{0})
		h.Write([]byte(content))
		var digest [sha1.Size]byte
		id := hex.EncodeToString(h.Sum(digest[:0])[:8])
		if len(m.current.Queue) == Limit {
			m.removeQueued(0)
		}
		m.current.Queue = append(m.current.Queue, QueuedMessage{ID: id, Text: text})
		// Match the original content without retaining hidden reminders.
		m.queueHashes = append(m.queueHashes, sha1.Sum([]byte(content)))
	case "dequeue":
		if len(m.current.Queue) > 0 {
			m.removeQueued(0)
		}
	case "remove":
		if i := slices.Index(m.queueHashes, sha1.Sum([]byte(content))); i >= 0 {
			m.removeQueued(i)
		}
	}
}

func (m *Metadata) removeQueued(i int) {
	m.current.Queue = slices.Delete(m.current.Queue, i, i+1)
	m.queueHashes = slices.Delete(m.queueHashes, i, i+1)
}
