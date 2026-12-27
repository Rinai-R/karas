package transcript

// From desktop-native/internal/app/hdc_items.go, hdc_ask.go and hdc_subagents.go.
// The Go host builds the same component model for MyGo and paired WebViews.
import (
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

type Card struct {
	Name    string            `json:"-"`
	Input   *jsonx.Object     `json:"-"`
	Summary string            `json:"gist,omitempty"`
	Icon    string            `json:"icon"`
	Kind    string            `json:"kind"`
	Answers map[string]string `json:"answers,omitempty"`
	Diffs   []DiffBlock       `json:"diffs,omitempty"`
}

type DiffBlock struct {
	Path  string        `json:"path"`
	Lines []msgDiffLine `json:"lines"`
}

type StepPart struct {
	Kind   string `json:"kind"`
	Count  int    `json:"count"`
	Custom string `json:"custom,omitempty"`
}

type Steps struct {
	Label   string     `json:"label"`
	Parts   []StepPart `json:"parts,omitempty"`
	Count   int        `json:"count,omitempty"`
	Seconds int64      `json:"seconds,omitempty"`
}

func hdcToolCard(t *jsonx.Object) *Card {
	in, _ := jsonx.AsObject(t.Val("input"))
	c := &Card{Name: str(t.Val("name")), Input: in, Summary: str(t.Val("summary")), Kind: "tool", Icon: "Wrench"}
	if url := str(in.Val("url")); url != "" && strings.Contains(strings.ToLower(c.Name), "fetch") {
		c.Summary = url
	}
	switch c.Name {
	case "Bash", "BashOutput", "eval":
		c.Icon = "SquareTerminal"
	case "Read":
		c.Icon = "FileText"
	case "Write":
		c.Icon = "FilePlus"
	case "Edit", "MultiEdit", "NotebookEdit", "apply_patch":
		c.Icon = "Pencil"
		path := str(in.Val("file_path"))
		add := func(change *jsonx.Object) {
			old, next := str(change.Val("old_string")), str(change.Val("new_string"))
			if old == "" && next == "" {
				return
			}
			file := str(change.Val("file_path"))
			if file == "" {
				file = path
			}
			c.Diffs = append(c.Diffs, DiffBlock{file, msgLineDiff(old, next)})
		}
		if changes, ok := in.Val("edits").([]any); ok {
			for _, raw := range changes {
				if change, ok := jsonx.AsObject(raw); ok {
					add(change)
				}
			}
		} else {
			add(in)
		}
	case "Grep", "Glob":
		c.Icon = "Search"
	case "WebFetch", "WebSearch":
		c.Icon = "Globe"
	case "Task", "Agent", "task", "subagent", "spawn_agent", "invoke_subagent":
		c.Kind, c.Icon = "agent", "Users"
	case "AskUserQuestion", "ask_user_question":
		c.Icon = "CircleHelp"
		raw, _ := in.Val("questions").([]any)
		var questions []string
		for _, row := range raw {
			q, _ := jsonx.AsObject(row)
			if text := str(q.Val("question")); text != "" {
				questions = append(questions, text)
			}
		}
		if len(questions) != 0 {
			c.Kind = "ask"
			c.Answers = hdcAskAnswers(str(t.Val("result")), questions)
		}
	case "TodoWrite", "todo_write", "todowrite", "update_plan", "update_steps":
		c.Kind, c.Icon = "todos", "ListChecks"
	default:
		if strings.HasPrefix(c.Name, "mcp__") {
			c.Icon = "Puzzle"
		}
	}
	return c
}

func hdcStepHead(it *Message) bool {
	return it.Kind == "thinking" || it.Kind == "tool" && it.Display != nil && it.Display.Kind != "agent" && it.Display.Kind != "ask"
}

// hdcStepGroups folds each contiguous run of tools and summary blocks. Agent
// and question cards stand on their own. Only the first row owns a run.
func hdcStepGroups(items []Message) {
	var tools []*Card
	for i := 0; i < len(items); {
		if !hdcStepHead(&items[i]) {
			i++
			continue
		}
		tools = tools[:0]
		j := i
		for j < len(items) && hdcStepHead(&items[j]) {
			if items[j].Kind == "tool" {
				tools = append(tools, items[j].Display)
			}
			j++
		}
		if len(tools) > 0 {
			parts := hdcStepsParts(tools)
			items[i].Steps = &Steps{
				Label:   hdcStepsSummaryFromParts(parts),
				Parts:   parts,
				Count:   len(tools),
				Seconds: int64(hdcStepsSpan(items, i, j).Seconds()),
			}
		}
		i = j
	}
}
