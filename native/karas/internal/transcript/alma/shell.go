package alma

import (
	"maps"
	"math"
	"slices"
	"strings"
	"time"
	"unicode/utf8"

	"regexp"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// Tool.JS shares these values with published snapshots. Replace, never edit, a trace.
type shellGroup struct {
	State      string      `json:"state"`
	StartedAt  int64       `json:"startedAt,omitempty"`
	ElapsedMS  *float64    `json:"elapsedMs,omitempty"`
	ExitCode   *int64      `json:"exitCode,omitempty"`
	Background bool        `json:"background,omitempty"`
	Steps      []shellStep `json:"steps,omitempty"`
	Truncated  bool        `json:"truncated,omitempty"`
}

type shellStep struct {
	Command   string   `json:"command"`
	State     string   `json:"state"`
	ElapsedMS *float64 `json:"elapsedMs,omitempty"`
	OffsetMS  *float64 `json:"offsetMs,omitempty"`
	ExitCode  *int64   `json:"exitCode,omitempty"`
	Runs      int64    `json:"runs,omitempty"`
}

// ShellRunning includes jobs whose launching tool already returned.
func (t *Tool) ShellRunning() bool {
	group, _ := t.vals["shell"].(shellGroup)
	return group.State == "running"
}

func shellTimestamp(value string) int64 {
	if tm, err := time.Parse(time.RFC3339Nano, value); err == nil {
		return tm.UnixMilli()
	}
	return 0
}

func shellMS(value any, scale float64) *float64 {
	n, ok := value.(float64)
	if !ok || !(n >= 0 && n <= 1<<53-1) {
		return nil
	}
	ms := n / scale
	return &ms
}

func shellInt(value any) (int64, bool) {
	n, ok := value.(float64)
	if !ok || math.Abs(n) > 1<<31-1 || n != math.Trunc(n) {
		return 0, false
	}
	return int64(n), true
}

func shellExit(value any) *int64 {
	if code, ok := shellInt(value); ok {
		return &code
	}
	return nil
}

func shellNode(node any, script string, base, size int64) (shellStep, bool) {
	lo, validLo := shellInt(get(node, "lo"))
	hi, validHi := shellInt(get(node, "hi"))
	if !validLo || !validHi || lo < 0 || hi <= lo || hi > size ||
		!utf8.RuneStart(script[base+lo]) || (base+hi < int64(len(script)) && !utf8.RuneStart(script[base+hi])) {
		return shellStep{}, false
	}
	state, _ := get(node, "state").(string)
	switch state {
	case "ok", "fail", "running", "pending", "skipped":
	default:
		return shellStep{}, false
	}
	command := truncateInline(script[base+lo:base+hi], 256)
	if len(script) > 4096 && len(command) == int(hi-lo) {
		command = strings.Clone(command)
	}
	step := shellStep{Command: command, State: state}
	if state == "pending" || state == "skipped" {
		return step, true
	}
	if runs, ok := shellInt(get(node, "runs")); ok && runs > 1 {
		step.Runs = runs
	}
	if state == "running" {
		step.OffsetMS = shellMS(get(node, "at"), 1e6)
	} else {
		step.ExitCode = shellExit(get(node, "st"))
	}
	step.ElapsedMS = shellMS(get(node, "ns"), 1e6)
	if step.ElapsedMS == nil && state != "running" {
		at, end := shellMS(get(node, "at"), 1e6), shellMS(get(node, "end_ns"), 1e6)
		if at != nil && end != nil && *end >= *at {
			elapsed := *end - *at
			step.ElapsedMS = &elapsed
		}
	}
	return step, true
}

func shellSteps(trace any, command string) ([]shellStep, bool) {
	// Unit offsets are bytes in the original script. Callouts, expanded argv and
	// history can contain secrets and are never sources for command text.
	script, ok := get(trace, "script").(string)
	if !ok {
		script = command
	} else if command != "" && !strings.HasSuffix(command, "\n…") && !strings.Contains(command, script) {
		return nil, false
	}
	units, _ := get(trace, "units").([]any)
	var steps []shellStep
	budget := 8192
	for _, unit := range units {
		budget--
		if budget < 0 {
			return steps, true
		}
		at, validAt := shellInt(get(unit, "at"))
		size, validSize := shellInt(get(unit, "bytes"))
		if !validAt || !validSize || at < 0 || size <= 0 || at+size > int64(len(script)) || truthy(get(unit, "callout")) {
			continue
		}
		nodes, _ := get(unit, "nodes").([]any)
		for _, node := range nodes {
			budget--
			if budget < 0 {
				return steps, true
			}
			if !is(node, "k", "simple") {
				continue
			}
			if step, ok := shellNode(node, script, at, size); ok {
				if len(steps) == 128 {
					return steps, true
				}
				steps = append(steps, step)
			}
		}
	}
	return steps, false
}

func (g *shellGroup) observe(details any, command string) {
	trace := get(details, "trace")
	if steps, truncated := shellSteps(trace, command); len(steps) > 0 {
		g.Steps, g.Truncated = steps, truncated
	}
	if elapsed := shellMS(get(details, "wallTimeMs"), 1); elapsed != nil {
		g.ElapsedMS = elapsed
	} else if elapsed := shellMS(get(details, "durationMs"), 1); elapsed != nil {
		g.ElapsedMS = elapsed
	} else if elapsed := shellMS(get(trace, "t_ns"), 1e6); elapsed != nil {
		g.ElapsedMS = elapsed
	}
	if code := shellExit(get(details, "exitCode")); code != nil {
		g.ExitCode = code
	} else if code := shellExit(get(trace, "status")); code != nil {
		g.ExitCode = code
	}
}

func (g *shellGroup) finish(details any, command, end string, failed bool) {
	// A launch trace only measured time up to the background handoff.
	if g.State == "running" {
		g.ElapsedMS = nil
	}
	g.observe(details, command)
	// Async completions can supply only a total, leaving the last trace partial.
	cloned := false
	for i, step := range g.Steps {
		if step.State != "running" && step.State != "pending" {
			continue
		}
		if !cloned {
			g.Steps = slices.Clone(g.Steps)
			cloned = true
		}
		g.Steps[i].State, g.Steps[i].OffsetMS = "unknown", nil
	}
	if g.ElapsedMS == nil && g.StartedAt > 0 {
		if tm := shellTimestamp(end); tm >= g.StartedAt {
			elapsed := float64(tm - g.StartedAt)
			g.ElapsedMS = &elapsed
		}
	}
	switch {
	case is(details, "status", "cancelled") || truthy(get(details, "cancelled")):
		g.State = "cancelled"
	case failed || is(details, "status", "failed") || (g.ExitCode != nil && *g.ExitCode != 0):
		g.State = "fail"
	default:
		g.State = "ok"
	}
}

func (p *Decoder) shellUpdate(e *jsonx.Object) (*Item, shellGroup) {
	kind := piCustomStr(e, "customType")
	data, _ := jsonx.AsObject(e.Val("data"))
	if (kind != "tool_execution_start" && kind != "tool_execution_update") || !is(data, "toolName", "bash") {
		return nil, shellGroup{}
	}
	it := p.call(piCustomStr(data, "toolCallId"))
	if it == nil || it.Tool.Name() != "Bash" || (it.Tool.Done() && !it.Tool.ShellRunning()) {
		return nil, shellGroup{}
	}
	group, _ := it.Tool.vals["shell"].(shellGroup)
	if group.StartedAt == 0 {
		group.StartedAt = shellTimestamp(piCustomStr(data, "startedAt"))
		if group.StartedAt == 0 && kind == "tool_execution_start" {
			group.StartedAt = shellTimestamp(piCustomStr(e, "timestamp"))
		}
	}
	group.State = "running"
	group.observe(data.Val("details"), it.Tool.Command())
	return it, group
}

// LiveShell overlays a transient extension event without touching the decoder.
func (p *Decoder) LiveShell(e *jsonx.Object) *Item {
	it, group := p.shellUpdate(e)
	if it == nil {
		return nil
	}
	copy := *it
	copy.Tool = &Tool{keys: slices.Clone(it.Tool.keys), vals: maps.Clone(it.Tool.vals)}
	copy.Tool.set("shell", group)
	return &copy
}

var wallTimeFooter = regexp.MustCompile(`\n{2,}Wall time: [0-9]+(?:\.[0-9]+)? seconds?\s*$`)

// ObserveShell runs after Pi registered the call, result or background notices.
func (p *Decoder) ObserveShell(e *jsonx.Object) {
	var m *jsonx.Object
	switch piCustomStr(e, "type") {
	case "custom":
		if it, group := p.shellUpdate(e); it != nil {
			it.Tool.set("shell", group)
		}
		return
	case "custom_message":
		m = e
	case "message":
		m, _ = jsonx.AsObject(e.Val("message"))
	default:
		return
	}
	details := m.Val("details")
	if is(m, "customType", "async-result") {
		jobs, _ := get(details, "jobs").([]any)
		if len(jobs) == 0 {
			p.shellJob(details, e, truthy(m.Val("display")))
		}
		for _, job := range jobs {
			p.shellJob(job, e, truthy(m.Val("display")))
		}
		return
	}
	if !is(m, "role", "toolResult") {
		return
	}
	it := p.call(piCustomStr(m, "toolCallId"))
	if it == nil || it.Tool.Name() != "Bash" {
		return
	}
	t := it.Tool
	group, _ := t.vals["shell"].(shellGroup)
	if async := get(details, "async"); is(async, "state", "running") || (get(async, "state") == nil && truthy(get(async, "jobId"))) {
		group.State, group.Background = "running", true
		group.observe(details, t.Command())
	} else {
		group.finish(details, t.Command(), piCustomStr(e, "timestamp"), t.IsError())
	}
	if group.Background || group.StartedAt != 0 || group.ElapsedMS != nil || group.ExitCode != nil || len(group.Steps) > 0 {
		t.set("shell", group)
		if get(details, "wallTimeNoticeEmitted") == true {
			if text, ok := t.vals["result"].(string); ok {
				if loc := wallTimeFooter.FindStringIndex(text); loc != nil {
					t.set("result", orUndef(text[:loc[0]]))
				}
			}
		}
	}
}

func (p *Decoder) shellJob(job any, e *jsonx.Object, display bool) {
	id, _ := get(job, "jobId").(string)
	if id == "" || (get(job, "type") != nil && !is(job, "type", "bash")) {
		return
	}
	var notice *Tool
	if display {
		for i := len(p.items) - 1; i >= 0; i-- {
			it := p.items[i]
			if it.Offset != p.offset || it.Kind != "notice" || it.Tool == nil {
				break
			}
			if it.Tool.ID() == id && it.Tool.Name() == "Bash" {
				notice = it.Tool
				break
			}
		}
	}
	call := p.jobs[id]
	t := notice
	if call != nil && call.Tool.Name() == "Bash" {
		t = call.Tool
	}
	if t == nil {
		return
	}
	group, _ := t.vals["shell"].(shellGroup)
	group.Background = true
	group.finish(job, t.Command(), piCustomStr(e, "timestamp"), false)
	t.set("shell", group)
	if notice != nil && notice != t {
		notice.set("shell", group)
	}
}
