package alma

import (
	"crypto/sha1"
	"slices"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// Meta holds the latest session state. An explicit clear serializes as [].
type Meta struct {
	Model          string          `json:"model,omitempty"`
	Effort         string          `json:"effort,omitempty"`
	PermissionMode string          `json:"permissionMode,omitempty"`
	GitBranch      string          `json:"gitBranch,omitempty"`
	ContextTokens  int64           `json:"contextTokens,omitempty"`
	Queue          []QueuedMessage `json:"queue,omitzero"`
	Todos          []TodoItem      `json:"todos,omitzero"`
}

// Metadata follows one validated transcript in file order.
type Metadata struct {
	current     Meta
	published   *Meta
	queueHashes [][sha1.Size]byte
	codexCwd    string
	codexBranch string
}

func (m *Metadata) Observe(agent string, e *jsonx.Object) {
	switch agent {
	case "claude":
		if !truthy(e.Val("isSidechain")) {
			m.observeClaude(e)
		}
	case "omp", "pi":
		m.observePi(e)
	case "codex":
		m.observeCodex(e)
	}
}

// Snapshot returns a read-only value that can outlive subsequent observations.
func (m *Metadata) Snapshot() *Meta {
	s, old := &m.current, m.published
	if s.Model == "" && s.Effort == "" && s.PermissionMode == "" && s.GitBranch == "" &&
		s.ContextTokens == 0 && s.Queue == nil && s.Todos == nil {
		m.published = nil
		return nil
	}
	sameQueue := old != nil && sameList(old.Queue, s.Queue)
	if sameQueue && old.Model == s.Model && old.Effort == s.Effort && old.PermissionMode == s.PermissionMode &&
		old.GitBranch == s.GitBranch && old.ContextTokens == s.ContextTokens && sameList(old.Todos, s.Todos) {
		return old
	}
	// Todo updates replace the entire list. Queue operations mutate it in place.
	next := *s
	if sameQueue {
		next.Queue = old.Queue
	} else {
		next.Queue = slices.Clone(s.Queue)
	}
	m.published = &next
	return &next
}

func sameList[T comparable](a, b []T) bool {
	return (a == nil) == (b == nil) && slices.Equal(a, b)
}

func stripMetadataReminders(s string) string {
	if strings.Contains(s, "<system-reminder>") {
		s = stripReminders(s)
		if strings.Contains(s, "<system-reminder>") {
			return ""
		}
	}
	return s
}

func metadataText(s string) string {
	s = stripMetadataReminders(s)
	text := strings.TrimSpace(s)
	if len(text) > 4000 {
		if short := truncate(text, 4000); short != text {
			return short
		}
	}
	if len(s) > len(text)+4000 {
		return strings.Clone(text)
	}
	return text
}
