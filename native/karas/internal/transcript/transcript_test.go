package transcript

import (
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

func TestOMPAppendAndIsolation(t *testing.T) {
	dir := t.TempDir()
	_, source, err := Prepare(dir, "job", "omp", dir, nil)
	if err != nil {
		t.Fatal(err)
	}
	file := filepath.Join(source, "job.jsonl")
	appendLine := func(text string) {
		t.Helper()
		f, err := os.OpenFile(file, os.O_WRONLY|os.O_CREATE|os.O_APPEND, 0600)
		if err != nil {
			t.Fatal(err)
		}
		defer f.Close()
		if _, err := f.WriteString(text); err != nil {
			t.Fatal(err)
		}
	}
	read := func() []Message {
		t.Helper()
		page, err := Read(source, "omp", dir, 0)
		if err != nil {
			t.Fatal(err)
		}
		if page == nil {
			return nil
		}
		return page.Messages
	}
	appendLine(fmt.Sprintf(`{"type":"title","title":""}
{"type":"session","id":"own","cwd":%q}
{"type":"message","message":{"role":"user","content":"prompt"}}
{"type":"message","message":{"role":"assistant","content":[{"type":"thinking","thinking":"hidden"},{"type":"text","text":"checking"},{"type":"toolCall","name":"bash","id":"t","arguments":{"command":"echo hi"}}]}}
{"type":"message","message":{"role":"toolResult","toolCallId":"t","content":[{"type":"text","text":"h`, dir))
	before := read()
	if len(before) != 3 || before[0].Kind != "user" || before[0].Text != "prompt" || before[1].Kind != "assistant" || before[1].Text != "checking" || before[2].Kind != "tool" || before[2].Tool.Val("name") != "Bash" || before[2].Tool.Val("done") != false {
		t.Fatal(before)
	}
	if input, _ := jsonx.AsObject(before[2].Tool.Val("input")); input.Val("command") != "echo hi" {
		t.Fatal("lost original command", before[2].Tool)
	}
	appendLine("i\"}]}}\n")
	after := read()
	if len(after) != 3 || after[2].Tool.Val("result") != "hi" || after[2].Tool.Val("done") != true || before[2].Tool.Has("result") {
		t.Fatal(before, after)
	}
	if got, _ := Read(source, "omp", t.TempDir(), 0); got != nil {
		t.Fatal("read outside workspace")
	}
	if err := os.WriteFile(filepath.Join(source, "other.jsonl"), []byte("{}\n"), 0600); err != nil {
		t.Fatal(err)
	}
	if got := read(); len(got) != 0 {
		t.Fatal("ambiguous session directory")
	}
	if err := os.WriteFile(filepath.Join(source, "live.json"), []byte(fmt.Sprintf(`{"session":{"file":"job.jsonl","id":"own","cwd":%q},"pending":{"timestamp":10,"text":"partial"}}`, dir)), 0600); err != nil {
		t.Fatal(err)
	}
	if got := read(); len(got) != 4 || got[3].Text != "partial" || !got[3].Streaming {
		t.Fatal(got)
	}
	appendLine(`{"type":"message","message":{"role":"assistant","timestamp":10,"content":[{"type":"text","text":"complete"}]}}` + "\n")
	if got := read(); len(got) != 4 || got[3].Text != "complete" || got[3].Streaming {
		t.Fatal(got)
	}
}

func TestOMPAsyncCommandUsesIntentAndKeepsOutputInDetails(t *testing.T) {
	dir := t.TempDir()
	file := filepath.Join(dir, "job.jsonl")
	data := fmt.Sprintf(`{"type":"session","id":"s","cwd":%q}
{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"a","name":"bash","arguments":{"i":"Build Android","command":"make apk"}}]}}
{"type":"message","message":{"role":"toolResult","toolCallId":"a","content":"Backgrounded as job bg_7","details":{"async":{"state":"running","jobId":"bg_7"}}}}
{"type":"custom_message","display":true,"customType":"async-result","content":"<system-notice>\nBackground job bg_7 (make apk) has completed.\nResume your work using the result below.\n\u001b[31mcompile error\u001b[0m\n</system-notice>","details":{"jobs":[{"type":"bash","jobId":"bg_7","label":"make apk","exitCode":2,"status":"failed"}]}}
`, dir)
	if err := os.WriteFile(file, []byte(data), 0600); err != nil {
		t.Fatal(err)
	}
	page, err := Read(dir, "omp", dir, 0)
	if err != nil || page == nil {
		t.Fatal(page, err)
	}
	got := page.Messages
	if err != nil || len(got) != 2 || got[1].Kind != "notice" || got[1].Event == nil {
		t.Fatal(got, err)
	}
	m := got[1]
	if ev := m.Event; ev.Name != "Build Android" || ev.State != "failed" || ev.ExitCode == nil || *ev.ExitCode != 2 || m.Tool.Val("result") != "compile error" || strings.Contains(m.Text, "compile error") || strings.Contains(m.Text, "<system-notice>") {
		t.Fatal(m.Text, ev, m.Tool)
	}
}

func TestPiSkillAndHiddenExtensions(t *testing.T) {
	dir := t.TempDir()
	data := fmt.Sprintf(`{"type":"session","id":"s","cwd":%q}
{"type":"message","message":{"role":"user","content":"<skill name=\"review\" location=\"/skills/review\">\ninternal text\n</skill>\n\ncheck the diff"}}
{"type":"message","message":{"role":"custom","display":false,"content":"hidden extension"}}
{"type":"message","message":{"role":"custom","display":true,"content":"<system-notice>ready</system-notice>"}}
`, dir)
	if err := os.WriteFile(filepath.Join(dir, "pi.jsonl"), []byte(data), 0600); err != nil {
		t.Fatal(err)
	}
	page, err := Read(dir, "pi", dir, 0)
	if err != nil || page == nil {
		t.Fatal(page, err)
	}
	got := page.Messages
	if err != nil || len(got) != 3 || got[0].Command != "input" || got[0].Text != "/skill:review" || got[1].Kind != "user" || got[1].Text != "check the diff" || got[2].Kind != "notice" || got[2].Text != "ready" {
		t.Fatal(got, err)
	}
}

func TestClaudeQueueAndTaskNotification(t *testing.T) {
	dir := t.TempDir()
	file := filepath.Join(dir, "main.jsonl")
	data := fmt.Sprintf(`{"type":"attachment","sessionId":"main","cwd":%q,"attachment":{"type":"queued_command","prompt":"check this<system-reminder>hidden</system-reminder>","origin":{"kind":"human"}}}
{"type":"assistant","sessionId":"other","message":{"content":"other session"}}
{"type":"user","sessionId":"main","isMeta":true,"message":{"content":"hidden"}}
{"type":"assistant","sessionId":"main","message":{"content":[{"type":"tool_use","name":"Bash","id":"t","input":{"command":"make"}}]}}
{"type":"user","sessionId":"main","message":{"content":[{"type":"tool_result","tool_use_id":"t","content":"running in background with ID: build"}]}}
{"type":"user","sessionId":"main","message":{"content":"<task-notification><task-id>build</task-id><summary>Background command \"Build\" completed</summary><result>all good</result></task-notification>"}}
`, dir)
	if err := os.WriteFile(file, []byte(data), 0600); err != nil {
		t.Fatal(err)
	}
	page, err := Read(file, "claude", dir, 0)
	if err != nil || page == nil {
		t.Fatal(page, err)
	}
	got := page.Messages
	if err != nil || len(got) != 3 || !got[0].Queued || got[0].Text != "check this" || got[1].Kind != "tool" || got[2].Event == nil || got[2].Event.State != "done" || got[2].Tool.Val("result") != "all good" {
		t.Fatal(got, err)
	}
	if input, _ := jsonx.AsObject(got[2].Tool.Val("input")); input.Val("command") != "make" {
		t.Fatal("lost task command", got[2].Tool)
	}
}

func TestClaudeOutputStaysWithinSession(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CLAUDE_CODE_TMPDIR", tmp)
	r := reader{binding: binding{cwd: tmp, id: "main"}}
	base := "claude"
	if uid := os.Getuid(); uid >= 0 {
		base = fmt.Sprintf("claude-%d", uid)
	}
	dir := filepath.Join(tmp, base, claudeProject(tmp), r.id, "tasks")
	if err := os.MkdirAll(dir, 0700); err != nil {
		t.Fatal(err)
	}
	file := filepath.Join(dir, "task.output")
	if err := os.WriteFile(file, []byte("\x1b[32mbuilt\x1b[0m\n"), 0600); err != nil {
		t.Fatal(err)
	}
	if r.claudeOutput("task", file) != "built" || r.claudeOutput("other", file) != "" {
		t.Fatal("wrong task output")
	}
	r.id = "other"
	if r.claudeOutput("task", file) != "" {
		t.Fatal("read another session's task output")
	}
	r.id = "main"
	link := filepath.Join(dir, "redirect.output")
	if err := os.Symlink(file, link); err == nil && r.claudeOutput("redirect", link) != "" {
		t.Fatal("followed a task symlink")
	}
}

func TestCodexLaunchAndMirrorEvents(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("CODEX_HOME", dir)
	_, source, err := Prepare(dir, "launch", "codex", dir, nil)
	if err != nil {
		t.Fatal(err)
	}
	const id = "01a2b33c-186b-7212-b119-73c29b53adb1"
	logs := "2026-12-26T16:43:09.845672Z  INFO session_loop{thread_id=" + id + "}: codex_core::session: new\n"
	folder := filepath.Join(dir, "sessions", "2026", "12", "26")
	if err := os.MkdirAll(folder, 0700); err != nil {
		t.Fatal(err)
	}
	filename := filepath.Join(folder, "rollout-2026-12-26T16-43-09-"+id+".jsonl")
	data := fmt.Sprintf(`{"type":"session_meta","payload":{"id":%q,"source":"cli","cwd":%q}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>hidden</environment_context>"}]}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"probe"}]}}
{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"probe"}]}}}
{"type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"tool","arguments":"{\"cmd\":\"pwd\"}"}}
{"type":"response_item","payload":{"type":"function_call_output","call_id":"tool","output":"ok"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"{\"risk_level\":\"low\",\"outcome\":\"allow\"}"}]}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"done<oai-mem-citation>internal</oai-mem-citation>"}]}}
{"type":"event_msg","payload":{"type":"agent_message","message":"done"}}
{"type":"event_msg","payload":{"type":"turn_aborted"}}
`, id, dir)
	if err := os.WriteFile(filename, []byte(data), 0600); err != nil {
		t.Fatal(err)
	}
	if got, err := Read(source, "codex", dir, 0); err != nil || got != nil {
		t.Fatal("must not attach from cwd alone", got, err)
	}
	if err := os.WriteFile(filepath.Join(source, "codex-tui.log"), []byte(logs), 0600); err != nil {
		t.Fatal(err)
	}
	page, err := Read(source, "codex", dir, 0)
	if err != nil || page == nil {
		t.Fatal(page, err)
	}
	got := page.Messages
	if err != nil || len(got) != 4 || got[0].Kind != "user" || got[0].Text != "probe" || got[1].Kind != "tool" || got[1].Tool.Val("name") != "Bash" || got[1].Tool.Val("summary") != "pwd" || got[1].Tool.Val("result") != "ok" || got[2].Kind != "assistant" || got[2].Text != "done" || got[3].Kind != "notice" || got[3].Text != "Interrupted" {
		t.Fatal(got, err)
	}
}

func TestPromptRequiresVisibleCursorAndCompleteMenu(t *testing.T) {
	const ask = "Would you like to run the following command?\n\n$ echo hello\n\n  1. Yes, proceed (y)\n› 2. No, and tell Codex what to do differently (esc)\n\nPress enter to confirm or esc to cancel"
	q := Prompt("codex", ask)
	if q == nil || q.Command != "$ echo hello" || q.Selected != 1 || !slices.Equal(q.Keys(0), []string{"up", "enter"}) || q.Keys(2) != nil {
		t.Fatal(q)
	}
	for _, stale := range []string{ask + "\n› new input", strings.Replace(ask, "›", " ", 1), strings.Replace(ask, "  1.", "› 1.", 1), strings.Replace(ask, "2.", "3.", 1)} {
		if q := Prompt("codex", stale); q != nil {
			t.Fatal("unsafe choice", q)
		}
	}
	const strict = `╭─ Allow tool: bash ────────╮
│ Command: echo hello       │
│ ❯ Approve                 │
│   Approve for session     │
│   Deny                    │
├───────────────────────────┤
│ ⌃⏎/⌃Q approve · ⎋ deny    │
╰───────────────────────────╯`
	q = Prompt("omp", strict)
	if q == nil || !slices.Equal(q.Choices, []string{"Approve", "Deny"}) || !slices.Equal(q.Keys(0), []string{"ctrl+q"}) || !slices.Equal(q.Keys(1), []string{"esc"}) || Prompt("omp", strict+"\nOutput") != nil {
		t.Fatal(q)
	}
}

func TestKittyImageGridPreservesSurroundingInput(t *testing.T) {
	grid := strings.Repeat(strings.Repeat("\U0010eeee\u0305\u030d", 100)+"\n", 100)
	text := jsonx.MarshalString("前文\n\n" + grid + "正文 e\u0301 × 中文")
	r := historyReader(t, "omp", piHistoryHeader, `{"type":"message","message":{"role":"user","content":`+text+"}}\n")
	if len(r.messages) != 1 || r.messages[0].Text != "前文\n\n正文 e\u0301 × 中文" {
		t.Fatal("terminal image cells damaged surrounding text")
	}
	if !strings.Contains(r.decoder.Items()[0].Text, grid) {
		t.Fatal("display filtering changed the source record")
	}
}
