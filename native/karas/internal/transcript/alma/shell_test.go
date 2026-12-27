package alma

import (
	"strings"
	"testing"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

func shellEvent(t *testing.T, line string) *jsonx.Object {
	t.Helper()
	v, err := jsonx.Parse([]byte(line))
	if err != nil {
		t.Fatal(err)
	}
	return v.(*jsonx.Object)
}

func replayShell(t *testing.T, p *Decoder, line string) {
	t.Helper()
	e := shellEvent(t, line)
	p.Pi(e)
	p.ObserveShell(e)
}

const shellCall = `{"type":"message","id":"m","message":{"role":"assistant","content":[{"type":"toolCall","name":"bash","id":"b","arguments":{"command":"echo 数据; a | b && c"}}]}}`
const shellStart = `{"type":"custom","customType":"tool_execution_start","data":{"toolName":"bash","toolCallId":"b","startedAt":"2026-01-01T00:00:00Z"}}`

func TestShellTraceSourceAndTimings(t *testing.T) {
	p := NewDecoder(nil)
	replayShell(t, p, shellCall)
	replayShell(t, p, shellStart)
	replayShell(t, p, `{"type":"message","message":{"role":"toolResult","toolCallId":"b","isError":true,"details":{"wallTimeMs":25.75,"trace":{
		"script":"echo 数据; a | b && c","t_ns":18000000,"status":7,
		"units":[{"at":0,"bytes":11,"nodes":[
			{"k":"simple","lo":0,"hi":11,"state":"ok","runs":2,"st":0,"ns":1200000,"argv":["secret"]},
			{"k":"word","lo":5,"hi":11,"state":"ok"},
			{"k":"simple","lo":6,"hi":11,"state":"ok"},
			{"k":"simple","lo":0,"hi":12,"state":"ok"}]},
			{"at":13,"bytes":10,"nodes":[{"k":"pipeline","lo":0,"hi":5,"state":"fail"},
			{"k":"simple","lo":0,"hi":1,"state":"ok","at":2000000,"end_ns":12000000},
			{"k":"simple","lo":4,"hi":5,"state":"fail","ns":14000000,"st":7},
			{"k":"simple","lo":9,"hi":10,"state":"skipped"}]},
			{"source":"secret","bytes":6,"nodes":[{"k":"simple","lo":0,"hi":6,"state":"ok"}]}],
		"history":[{"command":"secret"}]}}}}`)
	tool := p.Items()[0].Tool
	want := `{"state":"fail","startedAt":1767225600000,"elapsedMs":25.75,"exitCode":7,"steps":[{"command":"echo 数据","state":"ok","elapsedMs":1.2,"exitCode":0,"runs":2},{"command":"a","state":"ok","elapsedMs":10},{"command":"b","state":"fail","elapsedMs":14,"exitCode":7},{"command":"c","state":"skipped"}]}`
	if got := jsonx.MarshalString(tool.JS().Val("shell")); got != want {
		t.Fatal(got)
	}
}

func TestShellLiveOverlayAndResolvedResult(t *testing.T) {
	p := NewDecoder(nil)
	replayShell(t, p, shellCall)
	replayShell(t, p, shellStart)
	it := p.Items()[0]
	start := it.Tool.JS()
	update := shellEvent(t, `{"type":"custom","customType":"tool_execution_update","data":{"toolName":"bash","toolCallId":"b","details":{"trace":{"script":"a | b","t_ns":8000000,"units":[{"at":0,"bytes":5,"nodes":[{"k":"simple","lo":0,"hi":1,"state":"running","at":1000000},{"k":"simple","lo":4,"hi":5,"state":"running","at":2000000}]}]}}}}`)
	live := p.LiveShell(update)
	if live == nil || live == it || live.Tool == it.Tool || live.ID != it.ID || !live.Tool.ShellRunning() {
		t.Fatal(live)
	}
	if got := jsonx.MarshalString(live.Tool.JS().Val("shell")); got != `{"state":"running","startedAt":1767225600000,"elapsedMs":8,"steps":[{"command":"a","state":"running","offsetMs":1},{"command":"b","state":"running","offsetMs":2}]}` {
		t.Fatal(got)
	}
	if !it.Tool.ShellRunning() || jsonx.MarshalString(it.Tool.JS().Val("shell")) != `{"state":"running","startedAt":1767225600000}` {
		t.Fatal(it.Tool.JS())
	}
	p.ObserveShell(update)
	during := it.Tool.JS()
	replayShell(t, p, `{"type":"message","timestamp":"2026-01-01T00:00:02Z","message":{"role":"toolResult","toolCallId":"b","content":"result"}}`)
	if it.Tool.ShellRunning() || p.LiveShell(update) != nil || it.Tool.JS().Val("result") != "result" {
		t.Fatal(it.Tool.JS())
	}
	if got := jsonx.MarshalString(it.Tool.JS().Val("shell")); got != `{"state":"ok","startedAt":1767225600000,"elapsedMs":2000,"steps":[{"command":"a","state":"unknown"},{"command":"b","state":"unknown"}]}` {
		t.Fatal(got)
	}
	if got := jsonx.MarshalString(during.Val("shell")); !strings.Contains(got, `"command":"b","state":"running","offsetMs":2`) {
		t.Fatal(got)
	}
	if got := jsonx.MarshalString(start.Val("shell")); got != `{"state":"running","startedAt":1767225600000}` {
		t.Fatal(got)
	}
}

func TestShellAsyncNoticeClosesOriginalCall(t *testing.T) {
	p := NewDecoder(nil)
	replayShell(t, p, shellCall)
	replayShell(t, p, shellStart)
	replayShell(t, p, `{"type":"message","message":{"role":"toolResult","toolCallId":"b","details":{"async":{"state":"running","jobId":"job-2","type":"bash"},"trace":{"t_ns":2000000}}}}`)
	tool := p.Items()[0].Tool
	before := tool.JS()
	if !tool.Done() || !tool.ShellRunning() {
		t.Fatal(before)
	}
	replayShell(t, p, `{"type":"custom_message","customType":"async-result","display":true,"timestamp":"2026-01-01T00:00:10Z","details":{"jobs":[{"jobId":"job-1","type":"task","status":"completed"},{"jobId":"job-2","type":"bash","status":"failed","exitCode":3,"durationMs":4500}]}}`)
	if tool.ShellRunning() || len(p.Items()) != 3 || p.Items()[1].Tool.JS().Has("shell") {
		t.Fatal(p.Items())
	}
	for _, item := range []*Item{p.Items()[0], p.Items()[2]} {
		if got := jsonx.MarshalString(item.Tool.JS().Val("shell")); got != `{"state":"fail","startedAt":1767225600000,"elapsedMs":4500,"exitCode":3,"background":true}` {
			t.Fatal(got)
		}
	}
	if got := jsonx.MarshalString(before.Val("shell")); got != `{"state":"running","startedAt":1767225600000,"elapsedMs":2,"background":true}` {
		t.Fatal(got)
	}
}

func TestShellNestedSource(t *testing.T) {
	trace := shellEvent(t, `{"script":"echo $(pwd)","units":[{"at":0,"bytes":11,"nodes":[
		{"k":"simple","lo":0,"hi":11,"state":"ok","argv":["echo","secret"]},
		{"k":"simple","lo":7,"hi":10,"state":"ok"},
		{"k":"simple","lo":0,"hi":0,"state":"ok"}]}]}`)
	steps, clipped := shellSteps(trace, "cd dir && echo $(pwd)")
	if clipped || len(steps) != 2 || steps[0].Command != "echo $(pwd)" || steps[1].Command != "pwd" {
		t.Fatal(steps)
	}
	if steps, _ := shellSteps(trace, "echo $VAR"); len(steps) != 0 {
		t.Fatal("accepted trace text from a different script")
	}
}
