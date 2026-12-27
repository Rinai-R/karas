package workbench

import (
	"encoding/json"
	"path/filepath"
	"testing"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
)

func TestDiscoveryDoesNotTransferAccessToReusedTerminal(t *testing.T) {
	base := t.TempDir()
	p := profile{
		Workspaces: []Workspace{{Name: "main", Path: base}},
		Sessions: []Session{
			{ID: "managed", Terminal: "t1", Created: 100, Workspace: "main"},
			{ID: "previous", Terminal: "t2", Created: 200, Workspace: "main", Imported: true, Archived: true},
		},
	}
	managed := hc.Terminal{ID: "t1", State: "live", CreatedMS: 100, Cwd: base, Labels: map[string]string{"karas_session": "managed"}}
	external := hc.Terminal{ID: "t2", State: "live", CreatedMS: 300, Cwd: filepath.Join(base, "client"), Argv: []string{"zsh"}}
	external.Foreground.Name = "omp"
	terms := []hc.Terminal{managed, external}
	index := map[string]hc.Terminal{"t1": managed, "t2": external}
	p = p.discover(terms, index)
	p = p.discover(terms, index)
	if len(p.Sessions) != 3 || len(p.Workspaces) != 2 {
		t.Fatalf("expected one new terminal and workspace, got %#v", p)
	}
	s := p.Sessions[2]
	if s.Agent != "omp" || s.Archived || !s.LocalOnly || s.ID == "previous" || matches(external, p.Sessions[1]) {
		t.Fatalf("reused address inherited stale session metadata: %#v", s)
	}
	for _, view := range []profile{p.shared(), p.persisted()} {
		if view.find(s.ID) != nil || view.workspace(s.Workspace) != nil || view.find("managed") == nil || view.find("previous") == nil {
			t.Fatalf("discovery leaked or lost registered entries: %#v", view)
		}
	}
	h := &Host{profile: p}
	params, err := json.Marshal(args{ID: s.ID, Workspace: s.Workspace, Title: "remote", Cols: 80, Rows: 24})
	if err != nil {
		t.Fatal(err)
	}
	for _, method := range []string{"chat.image", "chat.before", "chat.agent", "term.open", "term.history", "send", "rename", "archive", "share", "delete", "files"} {
		if _, err := h.Call(t.Context(), method, params, false); err == nil {
			t.Errorf("paired device was allowed to call %s on a private terminal", method)
		}
	}
	p.Sessions[2].Title = "renamed locally"
	saved := p.persisted()
	if restored := saved.find(s.ID); restored == nil || restored.Title != "renamed locally" || !restored.LocalOnly {
		t.Fatal("local rename or privacy flag lost on save")
	}
	delete(index, external.ID)
	p = p.discover(terms[:1], index)
	if p.find(s.ID) != nil || p.workspace(s.Workspace) != nil {
		t.Fatal("ended terminal or unused workspace remained in the desktop sidebar")
	}
}

func TestManagedShellExitPreservesChatsAndLiveChildren(t *testing.T) {
	p := profile{Sessions: []Session{
		{ID: "shell", Terminal: "t1", Agent: "Terminal", Created: 100},
		{ID: "chat", Terminal: "t2", Agent: "omp", Created: 101},
		{ID: "child", Terminal: "t3", Agent: "Terminal", Created: 102, DockOf: "shell"},
		{ID: "saved", Terminal: "t4", Agent: "Terminal", Created: 103, Archived: true},
	}}
	index := make(map[string]hc.Terminal)
	for _, s := range p.Sessions {
		state := "finished"
		if s.ID == "child" {
			state = "live"
		}
		index[s.Terminal] = hc.Terminal{ID: s.Terminal, State: state, CreatedMS: s.Created, Labels: map[string]string{"karas_session": s.ID}}
	}
	p.forgetSessions(p.exitedShells(index))
	if p.find("shell") != nil || p.find("chat") == nil || p.find("saved") == nil {
		t.Fatal("exiting a shell must only retire that terminal")
	}
	if child := p.find("child"); child == nil || child.DockOf != "" {
		t.Fatal("running terminal orphaned by the exit of its parent")
	}
}
