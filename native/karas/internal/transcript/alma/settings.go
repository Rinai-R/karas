package alma

import (
	"regexp"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// Adapted from yetone/alma server-go/internal/herdrtranscript/{settings,settings_other,text}.go.
var (
	reSetModel  = re("<local-command-stdout>(?:Set model to|Kept model as) (?:`([^`]+)`|([^\\s<]+))")
	reSetEffort = regexp.MustCompile(`<local-command-stdout>Set effort level to ([A-Za-z]+)`)
)

func setting(v any) string {
	s, _ := v.(string)
	if len(s) > 4096 || strings.ContainsAny(s, "<\r\n") {
		return ""
	}
	return s
}

func tokenCount(v any) float64 {
	if f, ok := v.(float64); ok && f > 0 && f < 1<<63 {
		return f
	}
	return 0
}

func (m *Metadata) context(tokens float64) {
	if tokens >= 1 && tokens < 1<<63 {
		m.current.ContextTokens = int64(tokens)
	}
}

func (m *Metadata) observeClaude(e *jsonx.Object) {
	s := &m.current
	if cwd, _ := e.Val("cwd").(string); cwd != "" {
		s.GitBranch = setting(e.Val("gitBranch"))
	}
	var text string
	switch e.Val("type") {
	case "queue-operation":
		m.observeQueue(e)
	case "permission-mode", "user":
		if mode := setting(e.Val("permissionMode")); mode != "" {
			s.PermissionMode = mode
		}
		if e.Val("type") == "user" {
			text, _ = get(e.Val("message"), "content").(string)
		}
	case "assistant":
		msg := e.Val("message")
		if model := setting(get(msg, "model")); model != "" {
			s.Model = model
			u := get(msg, "usage")
			m.context(tokenCount(get(u, "input_tokens")) + tokenCount(get(u, "cache_read_input_tokens")) + tokenCount(get(u, "cache_creation_input_tokens")))
		}
		if effort := setting(e.Val("effort")); effort != "" {
			s.Effort = strings.ToLower(effort)
		}
		m.observeTodoBlocks(msg, "tool_use", "input")
	case "system":
		switch e.Val("subtype") {
		case "compact_boundary":
			s.ContextTokens = 0
		case "local_command":
			text, _ = e.Val("content").(string)
		}
	}
	if !strings.Contains(text, "<local-command-stdout>") || truthy(e.Val("isMeta")) {
		return
	}
	text = stripMetadataReminders(text)
	if match := reSetModel.FindStringSubmatch(text); match != nil {
		model := match[1]
		if model == "" {
			model = match[2]
		}
		if setting(model) != "" {
			s.Model = strings.Clone(model)
		}
	}
	if match := reSetEffort.FindStringSubmatch(text); match != nil && setting(match[1]) != "" {
		s.Effort = strings.ToLower(strings.Clone(match[1]))
	}
}

func (m *Metadata) piLevel(v any) {
	if level := setting(v); level != "" {
		if level == "off" {
			level = ""
		}
		m.current.Effort = strings.ToLower(level)
	}
}

func piModel(model string, provider any) string {
	if id := setting(provider); id != "" && !strings.HasPrefix(model, id+"/") {
		return id + "/" + model
	}
	return model
}

func (m *Metadata) observePi(e *jsonx.Object) {
	s := &m.current
	switch e.Val("type") {
	case "session":
		s.GitBranch = setting(e.Val("gitBranch"))
	case "model_change":
		if model := setting(e.Val("modelId")); model != "" {
			s.Model = piModel(model, e.Val("provider"))
		} else if model := setting(e.Val("model")); model != "" {
			s.Model = model
		}
	case "thinking_level_change":
		m.piLevel(e.Val("thinkingLevel"))
	case "compaction":
		s.ContextTokens = 0
	case "message":
		msg := e.Val("message")
		switch get(msg, "role") {
		case "toolResult":
			m.observePiResult(msg)
		case "assistant":
			m.observeTodoBlocks(msg, "toolCall", "arguments")
			if model := setting(get(msg, "model")); model != "" {
				s.Model = piModel(model, get(msg, "provider"))
			}
			m.piLevel(get(msg, "thinkingLevel"))
			if is(msg, "stopReason", "error") || is(msg, "stopReason", "aborted") {
				return
			}
			u := get(msg, "usage")
			if explicit := tokenCount(get(u, "contextTokens")); explicit > 0 {
				m.context(explicit)
				return
			}
			inp := tokenCount(get(u, "input"))
			cr := tokenCount(get(u, "cacheRead"))
			cw := tokenCount(get(u, "cacheWrite"))
			// Split tool calls can carry a synthetic one-token cache read.
			if !(inp == 0 && cw == 0 && cr <= 1 && tokenCount(get(u, "output")) == 0) {
				m.context(inp + cr + cw)
			}
		}
	}
}

func (m *Metadata) observeCodex(e *jsonx.Object) {
	p, ok := jsonx.AsObject(e.Val("payload"))
	if !ok {
		return
	}
	switch e.Val("type") {
	case "session_meta":
		m.codexCwd = setting(p.Val("cwd"))
		m.codexBranch = setting(get(p.Val("git"), "branch"))
		m.current.GitBranch = m.codexBranch
	case "turn_context":
		m.codexTurn(p, "effort")
	case "compacted":
		m.current.ContextTokens = 0
	case "event_msg":
		switch p.Val("type") {
		case "thread_settings_applied":
			if ts := p.Val("thread_settings"); setting(get(ts, "model")) != "" {
				m.codexTurn(ts, "reasoning_effort")
			}
		case "token_count":
			u := get(p.Val("info"), "last_token_usage")
			m.context(tokenCount(get(u, "input_tokens")))
		}
	case "response_item":
		if p.Val("type") == "function_call" {
			name, _ := p.Val("name").(string)
			m.observeTodoTool(name, p.Val("arguments"), true)
		}
	}
}

func (m *Metadata) codexTurn(p any, effortKey string) {
	m.current.Model = setting(get(p, "model"))
	m.current.Effort = strings.ToLower(setting(get(p, effortKey)))
	m.current.GitBranch = m.codexBranch
	if cwd, _ := get(p, "cwd").(string); cwd != "" && cwd != m.codexCwd {
		m.current.GitBranch = ""
	}
}
