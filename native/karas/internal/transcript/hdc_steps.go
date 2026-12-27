// Adapted from yetone/alma desktop-native/internal/app at 236bf2a3. See LICENSE.alma.
package transcript

import (
	"regexp"
	"strconv"
	"strings"
	"time"
)

// hdc_items.go and hdc_stepspan.go
var stepSpaces = strings.NewReplacer("_", " ", "-", " ")

func hdcPlural(one, other string, n int) string {
	if n != 1 {
		one = other
	}
	return strings.ReplaceAll(one, "{{count}}", strconv.Itoa(n))
}

var hdcPastedRe = regexp.MustCompile(`</?pasted_content[^>]*>`)

// Kitty's Unicode image protocol stores one U+10EEEE plus row/column
// combining marks per cell. A terminal selection can include the entire grid.
var kittyGrid = regexp.MustCompile(`(?:\x{10EEEE}\p{M}*[ \t]*(?:\r?\n)?)+`)

// hdcDisplayQueued is displayQueued: text sent with <pasted_content> around
// it, shown without the tags.
func hdcDisplayQueued(text string) string {
	if strings.ContainsRune(text, '\U0010eeee') {
		text = kittyGrid.ReplaceAllString(text, "")
	}
	if !strings.Contains(text, "pasted_content") {
		return strings.TrimSpace(text)
	}
	return strings.TrimSpace(hdcPastedRe.ReplaceAllString(text, ""))
}

func hdcClip(s string, n int) string {
	if r := []rune(s); len(r) > n {
		return string(r[:n]) + "…"
	}
	return s
}

var hdcStepOrder = []string{"command", "edit", "read", "search", "web", "agent", "other"}

var hdcStepMCP = regexp.MustCompile(`^mcp__([^_]+(?:_[^_]+)*)__(.+)$`)

func hdcNormalizeStepTool(name string) string {
	s := strings.TrimSpace(name)
	switch {
	case strings.HasPrefix(s, "default_api:"):
		return s[len("default_api:"):]
	case strings.HasPrefix(s, "functions."):
		return s[len("functions."):]
	case strings.HasPrefix(s, "mcp_tools_"):
		return s[len("mcp_tools_"):]
	}
	return s
}

func hdcPrettyStepToolName(name string) string {
	s := hdcNormalizeStepTool(name)
	if strings.HasPrefix(s, "mcp__") {
		if m := hdcStepMCP.FindStringSubmatch(s); m != nil {
			s = m[2]
		}
	}
	s = stepSpaces.Replace(strings.TrimSpace(s))
	if r := []rune(s); len(r) > 0 {
		return strings.ToUpper(string(r[0])) + string(r[1:])
	}
	return s
}

func hdcStepKind(name string) string {
	switch strings.ToLower(hdcNormalizeStepTool(name)) {
	case "bash", "bashoutput", "shell", "exec_command", "local_shell", "run_command", "terminal":
		return "command"
	case "edit", "multiedit", "write", "notebookedit", "apply_patch", "edit_file", "write_file", "write_to_file", "replace_file_content", "multi_replace_file_content":
		return "edit"
	case "read", "view", "read_file", "view_file", "view_file_outline", "view_code_item", "list_dir":
		return "read"
	case "grep", "glob", "ls", "find", "search", "grep_search", "find_by_name", "search_files", "ripgrep":
		return "search"
	case "webfetch", "websearch", "web_search", "search_web", "read_url_content", "fetch_url":
		return "web"
	case "task", "agent", "invoke_subagent", "subagent":
		return "agent"
	}
	return "other"
}

var hdcStepEnglish = map[string][2]string{
	"command": {"ran {{count}} command", "ran {{count}} commands"},
	"edit":    {"edited {{count}} file", "edited {{count}} files"},
	"read":    {"read {{count}} file", "read {{count}} files"},
	"search":  {"searched once", "searched {{count}} times"},
	"web":     {"looked up {{count}} page", "looked up {{count}} pages"},
	"agent":   {"ran {{count}} subagent", "ran {{count}} subagents"},
	"other":   {"{{count}} other step", "{{count}} other steps"},
}

// hdcStepsSummary is useStepsSummary: "Ran 4 commands, edited 2 files".
// Unclassified tools surface their own concise summary or prettified name
// instead of an opaque "1 other step" whenever possible.
func hdcStepsParts(tools []*Card) []StepPart {
	counts := map[string]int{}
	files := map[string]bool{}
	var others []*Card
	for _, t := range tools {
		k := hdcStepKind(t.Name)
		if k == "edit" {
			path := str(t.Input.Val("file_path"))
			if path == "" {
				path = str(t.Input.Val("path"))
			}
			if path != "" {
				if files[path] {
					continue
				}
				files[path] = true
			}
		}
		if k == "other" {
			others = append(others, t)
		}
		counts[k]++
	}
	var parts []StepPart
	for _, k := range hdcStepOrder {
		if n := counts[k]; n > 0 {
			p := StepPart{Kind: k, Count: n}
			if k == "other" {
				p.Custom = hdcOtherStepsLabel(others)
			}
			parts = append(parts, p)
		}
	}
	return parts
}

func hdcStepsSummaryFromParts(parts []StepPart) string {
	var out []string
	for _, p := range parts {
		if p.Kind == "other" && p.Custom != "" {
			out = append(out, p.Custom)
			continue
		}
		e := hdcStepEnglish[p.Kind]
		out = append(out, hdcPlural(e[0], e[1], p.Count))
	}
	line := strings.Join(out, ", ")
	if r := []rune(line); len(r) > 0 {
		return strings.ToUpper(string(r[0])) + string(r[1:])
	}
	return line
}

func hdcStepsSummary(tools []*Card) string {
	return hdcStepsSummaryFromParts(hdcStepsParts(tools))
}

func hdcOtherStepsLabel(others []*Card) string {
	if len(others) == 0 {
		return ""
	}
	if len(others) == 1 {
		if s := strings.TrimSpace(others[0].Summary); s != "" {
			return hdcClip(strings.Join(strings.Fields(s), " "), 56)
		}
		if nm := hdcPrettyStepToolName(others[0].Name); nm != "" {
			return nm
		}
		return ""
	}
	first := hdcPrettyStepToolName(others[0].Name)
	if first == "" {
		return ""
	}
	for _, t := range others[1:] {
		if hdcPrettyStepToolName(t.Name) != first {
			return ""
		}
	}
	return first + " ×" + strconv.Itoa(len(others))
}

// hdcStepsSpan is the span of the run items[from:to].
func hdcStepsSpan(items []Message, from, to int) time.Duration {
	var start time.Time
	for k := from - 1; k >= 0; k-- {
		if items[k].Kind != "recap" {
			start, _ = time.Parse(time.RFC3339Nano, items[k].Time)
			break
		}
	}
	end, _ := time.Parse(time.RFC3339Nano, items[to-1].Time)
	for k := to; k < len(items); k++ {
		if items[k].Kind == "recap" {
			continue
		}
		if tm, err := time.Parse(time.RFC3339Nano, items[k].Time); items[k].Kind == "assistant" && err == nil {
			end = tm
		}
		break
	}
	if start.IsZero() || end.IsZero() {
		return 0
	}
	d := end.Sub(start).Round(time.Second)
	if d < time.Second || d > 12*time.Hour {
		return 0
	}
	return d
}
