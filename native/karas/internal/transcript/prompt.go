package transcript

import (
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/prompt"
)

type Question struct {
	Title       string   `json:"title"`
	Command     string   `json:"command,omitempty"`
	Choices     []string `json:"choices"`
	Selected    int      `json:"selected"`
	Checked     []*bool  `json:"checked,omitempty"`
	Hints       string   `json:"hints,omitempty"`
	Submit      string   `json:"submit,omitempty"`
	Fingerprint string   `json:"fingerprint,omitempty"`
	menu        *prompt.PendingPrompt
}

func (q *Question) Keys(index int) []string {
	if q == nil || q.menu == nil || index < 0 || index >= len(q.Choices) {
		return nil
	}
	p := q.menu
	if index == len(p.Options) {
		if p.SubmitsByEnter() {
			return []string{"enter"}
		}
		if p.Submit != nil && p.Cursor >= 0 {
			return append(prompt.MoveKeys(p.Submit.Row-p.Cursor), "enter")
		}
		return nil
	}
	o := p.Options[index]
	if len(o.Keys) == 1 {
		return o.Keys[0]
	}
	delta, ok := p.StepsTo(p.RowOfOption(index))
	if !ok || o.Cycles || o.Free || len(o.Keys) > 0 {
		return nil
	}
	key := "enter"
	if o.Checked != nil {
		key = p.ToggleKey()
	}
	return append(prompt.MoveKeys(delta), key)
}

func Prompt(agent, screen string) *Question {
	if screen == "" || strings.ContainsAny(screen, "\x00\x1b") || !prompt.ScreenDialog(screen) {
		return nil
	}
	p := prompt.ParsePrompt(screen)
	if p == nil || len(p.Options) < 2 || p.MoreAbove > 0 || p.MoreBelow > 0 {
		return nil
	}
	q := &Question{menu: p, Selected: -1}
	if p.Question != nil {
		q.Title = *p.Question
	}
	if p.Hints != nil {
		q.Hints = *p.Hints
	}
	if c := p.Context; c != nil {
		parts := []string{c.Title, c.Queue}
		parts = append(parts, c.Detail...)
		if c.Command != nil {
			parts = append(parts, *c.Command)
		}
		if c.Raw != nil {
			parts = append(parts, *c.Raw)
		}
		q.Command = strings.TrimSpace(strings.Join(append(parts, c.Notes...), "\n"))
	}
	// Codex puts its command immediately below the question.
	if agent == "codex" && strings.HasPrefix(q.Title, "$ ") {
		q.Title, q.Command = q.Command, q.Title
	}
	if q.Title == "" {
		q.Title = "Choose an option"
	}
	if agent == "omp" && strings.HasPrefix(q.Title, "Allow tool:") {
		// Do not resurrect an old approval above newer terminal output.
		lines := strings.Split(strings.TrimSpace(screen), "\n")
		for i := len(lines) - 1; i >= 0; i-- {
			line := strings.TrimSpace(lines[i])
			if strings.HasPrefix(line, "╰─") && strings.HasSuffix(line, "╯") || strings.HasPrefix(line, "+-") && strings.HasSuffix(line, "+") {
				break
			}
			if line != "" && line != ">" && line != "❯" && !strings.HasPrefix(line, "π ") && !strings.HasPrefix(line, "╰─") && !strings.HasPrefix(line, "───") && !strings.HasPrefix(line, "~/") {
				return nil
			}
		}
	} else if i := strings.LastIndex(screen, q.Hints); q.Hints == "" || i < 0 || strings.Trim(strings.TrimSpace(screen[i+len(q.Hints):]), "─╰╯│└┘ ") != "" {
		return nil
	}
	for i, o := range p.Options {
		if o.Selected {
			if q.Selected >= 0 {
				return nil
			}
			q.Selected = i
		}
		q.Choices = append(q.Choices, o.Label)
		q.Checked = append(q.Checked, o.Checked)
		if q.Keys(i) == nil {
			return nil
		}
	}
	if p.Submit != nil || p.SubmitsByEnter() {
		q.Submit = "Submit"
		if p.Submit != nil {
			q.Submit = p.Submit.Label
			if p.Cursor == p.Submit.Row {
				q.Selected = len(q.Choices)
			}
		}
		q.Choices = append(q.Choices, q.Submit)
	}
	return q
}
