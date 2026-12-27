package workbench

import (
	"bytes"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
)

func TestOMPHistoryFeishuOrigins(t *testing.T) {
	const id = "01912345-a123-7abc-8123-123456789abc"
	const chat = "oc_123456789abcdef0123456789abcdef0"
	const reply = "[msg-router 主人发言 · 任务 #17] 主人刚在会话 feishu:" + chat + " 里回了：\n只检查这条消息"
	const stamp = "2026-12-01T10:30:00.000Z"
	const file = "job_" + id + ".md"
	data, folder := t.TempDir(), t.TempDir()
	t.Setenv("PI_CODING_AGENT_DIR", t.TempDir())
	write := func(name, text string) {
		t.Helper()
		if err := os.WriteFile(filepath.Join(folder, name), []byte(text), 0600); err != nil {
			t.Fatal(err)
		}
	}
	write("INDEX.md", "| 2026-12-01T10:30:00 | `work` | `work/"+file+"` | 125 | Test |\n")
	if err := os.Mkdir(filepath.Join(folder, "work"), 0700); err != nil {
		t.Fatal(err)
	}
	turn := func(role, text string) string { return fmt.Sprintf("## [%s] %s\n\n%s\n\n", stamp, role, text) }
	text := "# Test\n- id: `" + id + "`\n---\n" + turn("USER", reply) + turn("ASSISTANT", reply) +
		turn("USER", "Quoted\n"+reply) + turn("USER", "[Arona] 飞书 Example · 私聊") + strings.Repeat(turn("USER", "Later"), 121)
	write(filepath.Join("work", file), text)
	if _, err := LinkOMPHistory(data, folder, folder, chat, nil); err != nil {
		t.Fatal(err)
	}
	link, err := os.ReadFile(filepath.Join(data, historyLink))
	if err != nil || bytes.Contains(link, []byte(chat)) || bytes.Contains(link, []byte("只检查")) {
		t.Fatal("index should only keep routing flags and offsets", err)
	}
	hist, err := readOMPHistory(data)
	if err != nil {
		t.Fatal(err)
	}
	row := hist.rows[0]
	if row.Native || !row.Router || !row.Inbox || len(row.Replies) != 1 || len(row.Mentions) != 3 {
		t.Fatalf("misattributed a quoted reply or lost a reference: %+v", row)
	}
	latest, err := hist.page(row, "", 0, 0)
	if err != nil || latest.Start <= row.Replies[0] {
		t.Fatal("missing earlier text page", err)
	}
	older, err := hist.page(row, latest.Session, latest.Start, 0)
	if err != nil || len(older.Messages) != 5 || older.Messages[0].Offset != row.Replies[0] || older.Messages[0].Text != reply {
		t.Fatal("reply index did not land on the original user turn", err)
	}
	window, err := hist.page(row, latest.Session, 0, row.Replies[0])
	if err != nil || window.Next == 0 || window.Start != 0 || window.Messages[0].Text != reply || len(latest.Turns) != 124 {
		t.Fatal("turn list or direct jump omitted the Feishu reply", err)
	}
	if _, err := hist.page(row, latest.Session, 0, row.Replies[0]+1); err == nil {
		t.Fatal("accepted an offset inside a record")
	}
	write(filepath.Join("work", file), text+turn("USER", "Edited"))
	if _, err := hist.page(row, latest.Session, latest.Start, 0); err == nil {
		t.Fatal("mixed two revisions of an archive")
	}
	h := &Host{history: func() (*ompHistory, error) { return hist, nil }}
	for _, method := range []string{"history.list", "history.open", "history.at", "history.start", "chat.turns", "chat.before", "chat.image", "chat.agent"} {
		if _, err := h.Call(t.Context(), method, []byte(`{"id":"past-omp-`+id+`"}`), false); err == nil {
			t.Errorf("paired client got access to %s", method)
		}
	}
}

func TestOMPHistoryPreviewOwner(t *testing.T) {
	row := ompRecord{ID: pastPrefix + "session", Native: true, log: "session.jsonl"}
	for _, tc := range []struct {
		name, preview string
		owners        map[string]string
		want          string
		wantErr       error
	}{
		{"same owner", "A", map[string]string{row.log: "A"}, "A", nil},
		{"replaced", "A", map[string]string{row.log: "B"}, "", errHistoryChanged},
		{"exited", "A", nil, "", errHistoryChanged},
		{"ambiguous", "A", map[string]string{row.log: ""}, "", errHistoryChanged},
		{"became active", "", map[string]string{row.log: "B"}, "B", nil},
		{"inactive", "", nil, "", nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			id, err := row.owner(nil, &profile{}, tc.owners, tc.preview)
			if id != tc.want || err != tc.wantErr {
				t.Fatalf("owner = %q, %v", id, err)
			}
		})
	}
}

func TestOMPHistoryManagedBinding(t *testing.T) {
	const id = "01912345-a123-7abc-8123-123456789abc"
	const name = "job_" + id + ".jsonl"
	cwd, source := t.TempDir(), t.TempDir()
	row := ompRecord{ID: pastPrefix + id, Native: true, log: filepath.Join(cwd, name)}
	header := fmt.Sprintf(`{"type":"session","id":%q,"cwd":%q}`+"\n", id, cwd)
	if err := os.WriteFile(row.log, []byte(header), 0600); err != nil {
		t.Fatal(err)
	}
	s := Session{ID: "A", Terminal: "t1", Created: 10, Agent: "omp", Workspace: "work", HistoryID: row.ID, ResumeFile: row.log, Source: source, LocalOnly: true}
	p := profile{Sessions: []Session{s}, Workspaces: []Workspace{{Name: s.Workspace, Path: cwd}}}
	terms := []hc.Terminal{{ID: s.Terminal, CreatedMS: s.Created, State: "live", Labels: map[string]string{"karas_history": row.ID, "karas_session": s.ID}}}
	bind := func(active string) {
		t.Helper()
		live := fmt.Sprintf(`{"session":{"id":%q,"file":%q,"cwd":%q}}`, active, name, cwd)
		if err := os.WriteFile(filepath.Join(source, "live.json"), []byte(live), 0600); err != nil {
			t.Fatal(err)
		}
	}
	changed := func(expected string) {
		t.Helper()
		if got, err := row.owner(terms, &p, nil, expected); got != "" || err != errHistoryChanged {
			t.Fatalf("reused stale managed session %q, %v", got, err)
		}
	}
	changed(s.ID) // No extension binding yet.
	bind(id)
	if got, err := row.owner(terms, &p, nil, s.ID); got != s.ID || err != nil {
		t.Fatal(got, err)
	}
	changed("B")
	bind("another-session")
	changed(s.ID)
	changed("") // A second resume must recheck the binding too.
	bind(id)
	terms[0].CreatedMS++
	changed(s.ID)
	terms[0].State = "finished"
	changed(s.ID)
	row.Native, row.log = false, ""
	changed(s.ID) // Text previews can also have an explicit Open target.
}
