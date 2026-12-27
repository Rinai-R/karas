package alma

import (
	"regexp"
)

var reJobNamed = regexp.MustCompile(`(?:with ID: |\(ID: |\(task |agentId: )([A-Za-z0-9_-]{1,64})`)
var reOutputFile = re(`<output-file>\s*([^<\n]+?)\s*</output-file>`)

// bgCall is the tool call that started a background job.
type bgCall struct {
	name  any // `use.name ?? ''`, as written
	input any // `use.input ?? {}`
	// time is the call line's timestamp when it is a string.
	time    string
	hasTime bool
}

// Only the host that validated this session can resolve its task files.
func (p *Decoder) backgroundJob(raw string) *Tool {
	group := func(m []string) (string, bool) {
		if m == nil {
			return "", false
		}
		return m[1], true
	}
	taskID, _ := group(reTaskID.FindStringSubmatch(raw))
	inline, _ := group(reInlineResult.FindStringSubmatch(raw))
	knownUse, _ := group(reToolUseID.FindStringSubmatch(raw))
	var call *bgCall
	item := p.call(knownUse)
	if item == nil {
		item = p.jobs[taskID]
	}
	if item != nil {
		call = &bgCall{name: item.Tool.Name(), input: item.Tool.Input(), time: item.Time, hasTime: item.Time != ""}
	}
	result := ""
	if inline != "" {
		result = trim(unescapeXML(inline))
	}
	if result == "" && taskID != "" && p.jobFile != nil {
		if path, ok := group(reOutputFile.FindStringSubmatch(raw)); ok {
			result = p.jobFile(taskID, unescapeXML(path))
		}
	}
	if call == nil && result == "" {
		return nil
	}
	input := obj()
	var command any
	if call != nil {
		command = get(call.input, "command")
	}
	cmd, isCmd := command.(string)
	if isCmd {
		input.Set("command", truncate(cmd, 4000))
	}
	for _, k := range []string{"description", "prompt"} {
		if call == nil {
			break
		}
		if v, ok := get(call.input, k).(string); !isCmd && ok {
			input.Set(k, truncate(v, 4000))
		}
	}
	var name any = "Bash"
	if !isCmd && call != nil {
		name = call.name
	}
	var inputV any = undef
	if input.Len() > 0 {
		inputV = input
	}
	var started any = undef
	if call != nil && call.hasTime {
		started = call.time
	}
	return newTool("id", taskID, "name", name, "input", inputV, "result", orUndef(truncate(result, 6000)), "done", true, "started_at", started)
}
