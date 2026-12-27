package alma

import (
	"encoding/json"
	"slices"
	"testing"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

func observeRows(t *testing.T, m *Metadata, agent string, rows ...string) *Meta {
	t.Helper()
	for _, line := range rows {
		v, err := jsonx.Parse([]byte(line))
		if err != nil {
			t.Fatal(err)
		}
		m.Observe(agent, v.(*jsonx.Object))
	}
	return m.Snapshot()
}

func TestMetadataQueueReplay(t *testing.T) {
	var m Metadata
	if got := observeRows(t, &m, "claude",
		`{"type":"queue-operation","operation":"enqueue","content":"<agent-message from=\"peer\">hidden</agent-message>"}`); got != nil {
		t.Fatal(got)
	}
	before := observeRows(t, &m, "claude",
		`{"type":"queue-operation","operation":"enqueue","timestamp":"t3","content":"second"}`,
		`{"type":"queue-operation","operation":"enqueue","timestamp":"t8","content":"fourth<system-reminder>r</system-reminder>"}`,
		`{"type":"queue-operation","operation":"enqueue","timestamp":"t9","content":"fourth"}`)
	after := observeRows(t, &m, "claude",
		`{"type":"queue-operation","operation":"dequeue"}`,
		`{"type":"queue-operation","operation":"remove","content":"fourth","reason":"absorbed_mid_turn"}`)
	// IDs from Alma's claude-queue golden fixture include the original reminder.
	want := QueuedMessage{ID: "2a5618f8420c579a", Text: "fourth"}
	if len(before.Queue) != 3 || before.Queue[0].ID != "fdc6a88b01b8071a" || before.Queue[1] != want || !slices.Equal(after.Queue, []QueuedMessage{want}) {
		t.Fatal(before, after)
	}
	if got := observeRows(t, &m, "claude", `{"type":"queue-operation","operation":"remove","content":"fourth"}`); got != after {
		t.Fatal("unmatched remove changed snapshot")
	}
	clear := observeRows(t, &m, "claude", `{"type":"queue-operation","operation":"dequeue"}`)
	if b, err := json.Marshal(clear); err != nil || string(b) != `{"queue":[]}` {
		t.Fatal(string(b), err)
	}
}

func TestMetadataClaudeMainChain(t *testing.T) {
	var m Metadata
	got := observeRows(t, &m, "claude",
		`{"type":"user","cwd":"/repo","gitBranch":"main","permissionMode":"plan"}`,
		`{"type":"assistant","effort":"High","message":{"model":"opus","usage":{"input_tokens":10,"cache_read_input_tokens":2000,"cache_creation_input_tokens":300},"content":[{"type":"tool_use","name":"TodoWrite","input":{"todos":[{"content":"Build","status":"in-progress","activeForm":"Building"}]}}]}}`,
		`{"type":"assistant","isSidechain":true,"message":{"model":"other","content":[{"type":"tool_use","name":"TodoWrite","input":{"todos":[]}}]}}`,
		`{"type":"system","subtype":"local_command","content":"<local-command-stdout>Set model to `+"`Fable 5.1`"+`</local-command-stdout>"}`)
	if got.Model != "Fable 5.1" || got.Effort != "high" || got.PermissionMode != "plan" || got.GitBranch != "main" || got.ContextTokens != 2310 || !slices.Equal(got.Todos, []TodoItem{{"Build", "in_progress", "Building"}}) {
		t.Fatal(got)
	}
	if next := observeRows(t, &m, "claude", `{"type":"system","subtype":"compact_boundary","cwd":"/other"}`); next.ContextTokens != 0 || next.GitBranch != "" {
		t.Fatal(next)
	}
}

func TestMetadataCodexTurnSwitch(t *testing.T) {
	var m Metadata
	got := observeRows(t, &m, "codex",
		`{"type":"session_meta","payload":{"cwd":"/repo","git":{"branch":"main"},"base_instructions":{"text":"private"}}}`,
		`{"type":"turn_context","payload":{"cwd":"/repo","model":"old","effort":"high"}}`,
		`{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":37},"total_token_usage":{"input_tokens":99}}}}`,
		`{"type":"event_msg","payload":{"type":"thread_settings_applied","thread_settings":{"model":"new","reasoning_effort":"XHigh"}}}`,
		`{"type":"response_item","payload":{"type":"function_call","name":"update_plan","arguments":"{\"plan\":[{\"step\":\"Read\",\"status\":\"done\"}]}"}}`)
	if got.Model != "new" || got.Effort != "xhigh" || got.ContextTokens != 37 || got.GitBranch != "main" || !slices.Equal(got.Todos, []TodoItem{{"Read", "completed", ""}}) {
		t.Fatal(got)
	}
	got = observeRows(t, &m, "codex",
		`{"type":"compacted","payload":{}}`,
		`{"type":"turn_context","payload":{"cwd":"/other","model":"new"}}`,
		`{"type":"response_item","payload":{"type":"function_call","name":"update_plan","arguments":{"plan":[]}}}`)
	if b, err := json.Marshal(got); err != nil || string(b) != `{"model":"new","todos":[]}` {
		t.Fatal(string(b), err)
	}
}

func TestMetadataPiIncrementalTodo(t *testing.T) {
	var m Metadata
	before := observeRows(t, &m, "omp",
		`{"type":"model_change","model":"model"}`,
		`{"type":"thinking_level_change","thinkingLevel":"High"}`,
		`{"type":"message","message":{"role":"assistant","usage":{"input":12,"cacheRead":2,"cacheWrite":1},"content":[{"type":"toolCall","name":"todo","arguments":{"list":[{"items":["Verify"]}]}}]}}`)
	mid := observeRows(t, &m, "omp",
		`{"type":"message","message":{"role":"assistant","usage":{"cacheRead":1},"content":[{"type":"toolCall","name":"todo","arguments":{"op":"done"}}]}}`,
		`{"type":"message","message":{"role":"toolResult","toolName":"todo","isError":true,"details":{"phases":[]}}}`)
	if mid != before || mid.Model != "model" || mid.Effort != "high" || mid.ContextTokens != 15 || !slices.Equal(mid.Todos, []TodoItem{{"Verify", "pending", ""}}) {
		t.Fatal(mid)
	}
	after := observeRows(t, &m, "omp",
		`{"type":"thinking_level_change","thinkingLevel":"off"}`,
		`{"type":"message","message":{"role":"toolResult","toolName":"todo","details":{"phases":[{"tasks":[{"content":"Verify","status":"done"}]}]}}}`)
	if after.Effort != "" || after.Todos[0].Status != "completed" || before.Todos[0].Status != "pending" {
		t.Fatal(before, after)
	}
}

func TestMetadataOpenCodeClear(t *testing.T) {
	var m Metadata
	name, input := OpencodeTool("todowrite", obj("todos", []any{obj("content", "Keep")}))
	m.ObserveItem(&Item{Kind: "tool", Tool: newTool("name", name, "input", input, "done", true)})
	before := m.Snapshot()
	it := &Item{Kind: "tool", Tool: newTool("name", name, "input", obj("todos", []any{}))}
	m.ObserveItem(it)
	if m.Snapshot() != before || len(before.Todos) != 1 {
		t.Fatal("incomplete call replaced todos")
	}
	it.Tool.set("done", true)
	m.ObserveItem(it)
	if got := m.Snapshot(); got.Todos == nil || len(got.Todos) != 0 {
		t.Fatal(got)
	}
}
