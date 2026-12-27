package alma

import "strings"

// Adapted from yetone/alma server-go/internal/herdrtranscript/todos.go.
type TodoItem struct {
	Content    string `json:"content"`
	Status     string `json:"status"`
	ActiveForm string `json:"activeForm,omitempty"`
}

func normalizeTodoStatus(raw string) string {
	switch strings.ToLower(strings.TrimSpace(raw)) {
	case "completed", "done":
		return "completed"
	case "in_progress", "in-progress":
		return "in_progress"
	default:
		return "pending"
	}
}

func todoStr(v any) string {
	s, _ := v.(string)
	return metadataText(s)
}

func parseTodoArray(out []TodoItem, arr []any, primaryKey string) []TodoItem {
	for _, raw := range arr {
		if len(out) == Limit {
			break
		}
		content := todoStr(get(raw, primaryKey))
		if content == "" && primaryKey != "content" {
			content = todoStr(get(raw, "content"))
		}
		if content == "" && primaryKey != "step" {
			content = todoStr(get(raw, "step"))
		}
		if content == "" && primaryKey != "title" {
			content = todoStr(get(raw, "title"))
		}
		if content == "" {
			continue
		}
		out = append(out, TodoItem{
			Content:    content,
			Status:     normalizeTodoStatus(todoStr(get(raw, "status"))),
			ActiveForm: todoStr(get(raw, "activeForm")),
		})
	}
	return out
}

func (m *Metadata) observeTodoTool(name string, input any, done bool) bool {
	var key, primary string
	switch name {
	case "TodoWrite", "todo_write", "todowrite":
		key, primary = "todos", "content"
	case "update_plan":
		key, primary = "plan", "step"
	case "update_steps":
		key, primary = "steps", "title"
	default:
		return false
	}
	if s, ok := input.(string); ok {
		input, _ = parseJSONString(s)
	}
	arr, ok := get(input, key).([]any)
	if !ok {
		return false
	}
	out := parseTodoArray(make([]TodoItem, 0, min(len(arr), Limit)), arr, primary)
	if len(out) == 0 && !done {
		return false
	}
	m.current.Todos = out
	return true
}

// ObserveItem accepts a normalized OpenCode item after its result has been applied.
func (m *Metadata) ObserveItem(it *Item) {
	if it == nil || it.Kind != "tool" || it.Tool == nil || it.Tool.IsError() {
		return
	}
	m.observeTodoTool(it.Tool.Name(), it.Tool.Input(), it.Tool.Done())
}

func (m *Metadata) observeTodoBlocks(msg any, blockType, inputKey string) {
	content, _ := get(msg, "content").([]any)
	for i := len(content) - 1; i >= 0; i-- {
		b := content[i]
		if !is(b, "type", blockType) {
			continue
		}
		name, _ := get(b, "name").(string)
		args := get(b, inputKey)
		if m.observeTodoTool(name, args, true) {
			return
		}
		if blockType == "toolCall" && name == "todo" && m.observePiTodo(args) {
			return
		}
	}
}

// Incremental omp calls such as start and done need the result's full list.
func (m *Metadata) observePiTodo(args any) bool {
	items, hasItems := get(args, "items").([]any)
	list, hasList := get(args, "list").([]any)
	if !hasItems && !hasList {
		return false
	}
	out := make([]TodoItem, 0, min(len(items), Limit))
	add := func(items []any) {
		for _, x := range items {
			if len(out) == Limit {
				break
			}
			if s := todoStr(x); s != "" {
				out = append(out, TodoItem{Content: s, Status: "pending"})
			}
		}
	}
	add(items)
	for _, ph := range list {
		items, _ := get(ph, "items").([]any)
		add(items)
	}
	m.current.Todos = out
	return true
}

func (m *Metadata) observePiResult(msg any) {
	if get(msg, "isError") == true || !(is(msg, "toolName", "todo") || is(msg, "toolName", "TodoWrite")) {
		return
	}
	phases, ok := get(get(msg, "details"), "phases").([]any)
	if !ok {
		return
	}
	out := []TodoItem{}
	for _, ph := range phases {
		tasks, _ := get(ph, "tasks").([]any)
		out = parseTodoArray(out, tasks, "content")
	}
	m.current.Todos = out
}
