package workbench

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
)

func foregroundPID(t hc.Terminal) int {
	if t.Foreground.PID > 0 {
		return t.Foreground.PID
	}
	return t.PID
}

func terminalFolder(t hc.Terminal) string {
	if filepath.IsAbs(t.Foreground.Cwd) {
		return filepath.Clean(t.Foreground.Cwd)
	}
	return filepath.Clean(t.Cwd)
}

func externalAgent(t hc.Terminal) string {
	for _, name := range []string{t.Agent, t.Foreground.Name, firstArg(t.Foreground.Argv), firstArg(t.Argv)} {
		bin := strings.TrimSuffix(strings.ToLower(filepath.Base(name)), ".exe")
		switch bin {
		case "claude", "claude-code", "claude code":
			return "Claude"
		case "codex", "codex-cli":
			return "Codex"
		case "omp", "oh-my-pi":
			return "omp"
		case "opencode":
			return "OpenCode"
		case "pi":
			return "pi"
		}
	}
	return "Terminal"
}

func firstArg(argv []string) string {
	if len(argv) == 0 {
		return ""
	}
	return argv[0]
}

func externalTitle(t hc.Terminal, s Session) string {
	if t.Name != "" {
		return t.Name
	}
	title := strings.TrimSpace(t.Title)
	if s.Agent == "omp" || s.Agent == "pi" {
		// The spinner in an OSC title changes every frame.
		if head, rest, ok := strings.Cut(title, " "); ok && head == "π" {
			symbol, label, _ := strings.Cut(rest, " ")
			if len([]rune(symbol)) == 1 {
				title = label
			} else {
				title = rest
			}
		} else {
			title = strings.TrimPrefix(title, "π: ")
		}
	}
	if title != "" {
		return title
	}
	return s.Agent + " · " + s.Terminal
}

func (p *profile) localWorkspace(t hc.Terminal) string {
	path := terminalFolder(t)
	if !filepath.IsAbs(path) {
		return ""
	}
	for _, w := range p.Workspaces {
		if w.Path == path {
			return w.Name
		}
	}
	if current, err := os.Stat(path); err == nil {
		for _, w := range p.Workspaces {
			if saved, err := os.Stat(w.Path); err == nil && os.SameFile(current, saved) {
				return w.Name
			}
		}
	}
	base := filepath.Base(path)
	if space, _, ok := strings.Cut(t.Labels["where"], " / "); ok && space != "" {
		base = space
	}
	if base == "All" || base == string(filepath.Separator) || strings.ContainsAny(base, ":\r\n") {
		base = "Herdr"
	}
	name := base
	for i := 2; p.workspace(name) != nil; i++ {
		name = fmt.Sprintf("%s %d", base, i)
	}
	p.Workspaces = append(p.Workspaces, Workspace{Name: name, Path: path, LocalOnly: true})
	return name
}

// Shells have no agent transcript to reopen. Keep archived shells and all agent chats.
func (p profile) exitedShells(index map[string]hc.Terminal) map[string]bool {
	var exited map[string]bool
	for _, s := range p.Sessions {
		if s.Agent != "Terminal" || s.Archived || s.Imported && s.LocalOnly {
			continue
		}
		t := index[s.Terminal]
		if matches(t, s) && t.State != "finished" {
			continue
		}
		if exited == nil {
			exited = make(map[string]bool)
		}
		exited[s.ID] = true
	}
	return exited
}

func (p *profile) forgetSessions(ids map[string]bool) {
	p.Sessions = slices.DeleteFunc(p.Sessions, func(s Session) bool { return ids[s.ID] })
	for i := range p.Sessions {
		if ids[p.Sessions[i].DockOf] {
			p.Sessions[i].DockOf = ""
		}
	}
	p.removeUnusedFolders()
}

// Preserve Karas metadata, but follow hc for terminals opened and closed elsewhere.
func (p profile) discover(terms []hc.Terminal, index map[string]hc.Terminal) profile {
	seen := make(map[string]bool, len(terms))
	drop := false
	for _, s := range p.Sessions {
		t := index[s.Terminal]
		if matches(t, s) && t.State == "live" {
			seen[s.Terminal] = true
		} else if s.LocalOnly && s.Imported {
			drop = true
		}
	}
	changed := drop
	if drop {
		p = p.clone()
		p.Sessions = slices.DeleteFunc(p.Sessions, func(s Session) bool {
			t := index[s.Terminal]
			return s.LocalOnly && s.Imported && (!matches(t, s) || t.State != "live")
		})
		for i, s := range p.Sessions {
			if s.DockOf != "" && p.find(s.DockOf) == nil {
				p.Sessions[i].DockOf = ""
			}
		}
	}
	for _, t := range terms {
		if t.State != "live" || seen[t.ID] || t.ID == "" || strings.Contains(t.ID, "/") {
			continue
		}
		if !changed {
			p = p.clone()
			changed = true
		}
		ws := p.localWorkspace(t)
		if ws == "" {
			continue
		}
		// An address may be reused by a later instance of herdr-core.
		id := fmt.Sprintf("hc-%s-%d", t.ID, t.CreatedMS)
		p.Sessions = append(p.Sessions, Session{ID: id, Terminal: t.ID, Created: t.CreatedMS,
			Workspace: ws, Agent: externalAgent(t), Imported: true, LocalOnly: true})
		seen[t.ID] = true
	}
	if drop {
		p.removeUnusedFolders()
	}
	return p
}

func (p *profile) removeUnusedFolders() {
	used := make(map[string]bool, len(p.Workspaces))
	for _, s := range p.Sessions {
		used[s.Workspace] = true
	}
	p.Workspaces = slices.DeleteFunc(p.Workspaces, func(w Workspace) bool {
		return w.LocalOnly && !used[w.Name]
	})
}

func (p profile) persisted() profile {
	p.Sessions = slices.Clone(p.Sessions)
	p.Workspaces = slices.Clone(p.Workspaces)
	p.Sessions = slices.DeleteFunc(p.Sessions, func(s Session) bool {
		return s.Imported && s.LocalOnly && s.Title == "" && !s.Archived && s.Owner == ""
	})
	p.removeUnusedFolders()
	return p
}

func (p profile) shared() profile {
	p.Sessions = slices.DeleteFunc(slices.Clone(p.Sessions), func(s Session) bool { return s.LocalOnly })
	p.Workspaces = slices.DeleteFunc(slices.Clone(p.Workspaces), func(w Workspace) bool { return w.LocalOnly })
	return p
}

func (h *Host) share(ctx context.Context, id string) error {
	return h.update(func(p *profile) error {
		s := p.find(id)
		if s == nil || !s.LocalOnly || s.DockOf != "" {
			return errors.New("unknown local session")
		}
		t, err := h.terminal(ctx, *s)
		if err != nil || t.State != "live" {
			return errors.New("this terminal is no longer running")
		}
		w := p.workspace(s.Workspace)
		if w == nil {
			return errors.New("unknown workspace")
		}
		if s.Title == "" {
			s.Title = externalTitle(t, *s)
		}
		s.LocalOnly, w.LocalOnly = false, false
		return nil
	})
}
