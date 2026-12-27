package transcript

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

func historyReader(t *testing.T, agent, header, body string) *reader {
	t.Helper()
	dir := t.TempDir()
	file := filepath.Join(dir, "main.jsonl")
	if err := os.WriteFile(file, []byte(fmt.Sprintf(header, dir)+body), 0600); err != nil {
		t.Fatal(err)
	}
	f, err := regular(file)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	r := &reader{binding: binding{agent: agent, id: "main", file: file, cwd: dir}}
	if err := r.update(f); err != nil || !r.identified {
		t.Fatal("unidentified history", err)
	}
	return r
}

const piHistoryHeader = `{"type":"message","message":{"role":"user","content":"before header"}}
{"type":"session","id":"main","cwd":%q}
`

func TestHistoryWholeRecordsAndCutoff(t *testing.T) {
	const prompt = `{"type":"message","message":{"role":"user","content":"你好"}}` + "\r\n"
	const call = `{"type":"message","message":{"role":"assistant","content":[{"type":"text","text":"checking"},{"type":"toolCall","name":"bash","id":"t","arguments":{"command":"pwd"}}]}}` + "\r\n"
	const latest = `{"type":"message","message":{"role":"user","content":"latest"}}` + "\n"
	result := `{"type":"message","message":{"role":"toolResult","toolCallId":"t","content":"ok","padding":"` + strings.Repeat("x", 70000) + `"}}` + "\n"
	r := historyReader(t, "omp", piHistoryHeader, prompt+call+latest+result+`{"type":"message"`)
	end, active := r.offset, r.decoder
	newer, before, err := r.history(end, 1)
	if err != nil || len(newer) != 1 || newer[0].Text != "latest" || before != r.first+int64(len(prompt+call)) {
		t.Fatal(newer, before, err)
	}
	pair, before, err := r.history(before, 1)
	if err != nil || len(pair) != 2 || pair[0].Text != "checking" || pair[1].Kind != "tool" || pair[1].Tool.Val("result") != "ok" || before != r.first+int64(len(prompt)) {
		t.Fatal(pair, before, err)
	}
	if pair[0].Offset != before || pair[1].Offset != before || pair[0].ID != r.messages[1].ID || pair[1].ID != r.messages[2].ID {
		t.Fatal("changed message identity", pair)
	}
	older, before, err := r.history(before, 1)
	if err != nil || len(older) != 1 || older[0].Text != "你好" || before != 0 || r.offset != end || r.decoder != active {
		t.Fatal(older, before, err)
	}
}

func TestHistoryDetachedToolImage(t *testing.T) {
	const call = `{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","name":"read","id":"t","arguments":{"path":"pic.png"}}]}}` + "\n"
	const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
	const result = `{"type":"message","message":{"role":"toolResult","toolCallId":"t","content":[{"type":"image","mimeType":"image/png","data":"` + png + `"}]}}` + "\n"
	gap := strings.Repeat(`{"type":"message","message":{"role":"user","content":"later"}}`+"\n", 1100)
	r := historyReader(t, "pi", piHistoryHeader, call+gap+result)
	rows, next, err := r.history(r.first+int64(len(call)), 1)
	if err != nil || len(rows) != 1 || rows[0].Kind != "tool" || next != 0 {
		t.Fatal(rows, next, err)
	}
	images, _ := rows[0].Tool.Val("result_images").([]any)
	if len(images) != 1 {
		t.Fatal("missing result image", rows[0].Tool)
	}
	im, ok := jsonx.AsObject(images[0])
	offset := r.offset - int64(len(result))
	if !ok || im.Val("offset") != float64(offset) {
		t.Fatal("image points outside result", im)
	}
	id := str(im.Val("id"))
	if data, err := r.historyImage(offset, id); err != nil || data != "data:image/png;base64,"+png {
		t.Fatal("missing image on replay", err)
	}
	if _, err := r.historyImage(rows[0].Offset, id); err == nil {
		t.Fatal("resolved image from the wrong record")
	}
}

func TestHistoryClaudeIdentity(t *testing.T) {
	const header = `{"type":"user","sessionId":"main","message":{"content":"unverified"}}
{"type":"user","sessionId":"main","cwd":%q,"message":{"content":"verified"}}
`
	const body = `{"type":"assistant","sessionId":"main","isSidechain":true,"message":{"content":"nested"}}
{"type":"user","sessionId":"other","message":{"content":"unrelated"}}
{"type":"assistant","sessionId":"main","message":{"content":"reply"}}
`
	r := historyReader(t, "claude", header, body)
	rows, next, err := r.history(r.offset, 10)
	if err != nil || len(rows) != 2 || rows[0].Text != "verified" || rows[1].Text != "reply" || next != 0 {
		t.Fatal(rows, next, err)
	}
	if _, _, err := r.history(0, 1); err == nil {
		t.Fatal("accepted a pre-verification cursor")
	}
}

func TestHistoryCodexDecoderEviction(t *testing.T) {
	const header = `{"type":"session_meta","payload":{"id":"main","source":"cli","cwd":%q}}` + "\n"
	const call = `{"type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"t","arguments":"{\"cmd\":\"pwd\"}"}}` + "\n"
	const result = `{"type":"response_item","payload":{"type":"function_call_output","call_id":"t","output":"ok"}}` + "\n"
	latest := strings.Repeat(`{"type":"event_msg","payload":{"type":"turn_aborted"}}`+"\n", 500)
	r := historyReader(t, "codex", header, call+result+latest)
	rows, next, err := r.history(r.offset, 500)
	if err != nil || len(rows) != 500 || next != r.first+int64(len(call+result)) {
		t.Fatal(len(rows), next, err)
	}
	rows, next, err = r.history(next, 500)
	if err != nil || len(rows) != 1 || rows[0].Tool.Val("result") != "ok" || next != 0 {
		t.Fatal(rows, next, err)
	}
}

func TestHistoryRejectsStaleFileAndInvalidOffsets(t *testing.T) {
	const body = `{"type":"message","message":{"role":"user","content":"own"}}` + "\n"
	r := historyReader(t, "omp", piHistoryHeader, body)
	for _, offset := range []int64{-1, 0, r.first + 1, r.offset + 1} {
		if _, _, err := r.history(offset, 1); err == nil {
			t.Fatal("accepted invalid cursor", offset)
		}
	}
	if err := os.Rename(r.file, r.file+".old"); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(r.file, []byte(fmt.Sprintf(piHistoryHeader, r.cwd)+body), 0600); err != nil {
		t.Fatal(err)
	}
	if _, _, err := r.history(r.offset, 1); err == nil {
		t.Fatal("read from a replacement transcript")
	}
}
