// Package workbench owns the host profile shared by the MyGo window and paired phones.
package workbench

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/google/uuid"
	"github.com/tidwall/jsonc"
)

type Workspace struct {
	Name      string   `json:"name"`
	Path      string   `json:"path"`
	Extra     []string `json:"extra,omitempty"`
	LocalOnly bool     `json:"localOnly,omitempty"`
}

type Bot struct {
	ID         string `json:"id"`
	Name       string `json:"name"`
	BasePrompt string `json:"basePrompt,omitempty"`
	Mascot     string `json:"mascot"`
	Avatar     string `json:"avatar,omitempty"`
	Color      string `json:"color,omitempty"`
	Image      string `json:"image,omitempty"`
}

type Session struct {
	ID         string `json:"id"`
	Title      string `json:"title"`
	Workspace  string `json:"workspace"`
	Owner      string `json:"owner"`
	Home       bool   `json:"home"`
	Agent      string `json:"agent"`
	Model      string `json:"model"`
	Effort     string `json:"effort"`
	BasePrompt string `json:"basePrompt"`
	Archived   bool   `json:"archived"`
	DockOf     string `json:"dockOf,omitempty"`
	Terminal   string `json:"address"`
	Created    int64  `json:"created"`
	Source     string `json:"source,omitempty"`
	HistoryID  string `json:"historyId,omitempty"`
	ResumeFile string `json:"resumeFile,omitempty"`
	Imported   bool   `json:"imported,omitempty"`
	LocalOnly  bool   `json:"localOnly"`
}

type profile struct {
	ID         string      `json:"id"`
	Workspaces []Workspace `json:"workspaces"`
	Bots       []Bot       `json:"bots"`
	Sessions   []Session   `json:"sessions"`
}

func writePrivate(file string, data []byte) error {
	tmp, err := os.CreateTemp(filepath.Dir(file), ".karas-*")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	if _, err = tmp.Write(data); err == nil {
		err = tmp.Sync()
	}
	if e := tmp.Close(); err == nil {
		err = e
	}
	if err != nil {
		return err
	}
	return os.Rename(tmp.Name(), file)
}

func loadProfile(dir, cwd string) (profile, error) {
	var p profile
	file := filepath.Join(dir, "workspace.json")
	data, err := os.ReadFile(file)
	if errors.Is(err, os.ErrNotExist) {
		root, err := directory(cwd)
		if err != nil {
			return p, err
		}
		name := filepath.Base(root)
		if name == "/" || name == "All" || strings.Contains(name, ":") {
			name = "Workspace"
		}
		p = profile{ID: uuid.NewString(), Workspaces: []Workspace{{Name: name, Path: root}}, Bots: []Bot{}, Sessions: []Session{}}
		return p, p.save(dir)
	}
	if err != nil {
		return p, err
	}
	if err = json.Unmarshal(data, &p); err != nil {
		return p, fmt.Errorf("workspace.json: %w", err)
	}
	if p.ID == "" || len(p.Workspaces) == 0 {
		return p, errors.New("invalid workspace.json: no profile or workspace")
	}
	return p, nil
}
func (p profile) save(dir string) error {
	// Discovering a running terminal is read-only. Persist only deliberate changes.
	p = p.persisted()
	b, err := json.MarshalIndent(p, "", "  ")
	if err != nil {
		return err
	}
	return writePrivate(filepath.Join(dir, "workspace.json"), b)
}
func (p profile) clone() profile {
	p.Workspaces = slices.Clone(p.Workspaces)
	p.Bots = slices.Clone(p.Bots)
	p.Sessions = slices.Clone(p.Sessions)
	return p
}
func (p profile) find(id string) *Session {
	for i := range p.Sessions {
		if p.Sessions[i].ID == id {
			return &p.Sessions[i]
		}
	}
	return nil
}
func (p profile) bot(id string) *Bot {
	for i := range p.Bots {
		if p.Bots[i].ID == id {
			return &p.Bots[i]
		}
	}
	return nil
}
func (p profile) workspace(name string) *Workspace {
	for i := range p.Workspaces {
		if p.Workspaces[i].Name == name {
			return &p.Workspaces[i]
		}
	}
	return nil
}
func directory(path string) (string, error) {
	if path == "" || path == "~" || strings.HasPrefix(path, "~/") {
		home, err := os.UserHomeDir()
		if err != nil {
			return "", err
		}
		path = filepath.Join(home, strings.TrimPrefix(strings.TrimPrefix(path, "~"), "/"))
	}
	path, err := filepath.Abs(path)
	if err != nil {
		return "", err
	}
	d, err := os.Stat(path)
	if err != nil {
		return "", err
	}
	if !d.IsDir() {
		return "", errors.New("choose a folder")
	}
	return path, nil
}
func (p *profile) addWorkspace(w Workspace) error {
	w.Name = strings.TrimSpace(w.Name)
	if w.Name == "" || w.Name == "All" || strings.ContainsAny(w.Name, ":\n\r") || p.workspace(w.Name) != nil {
		return errors.New("choose a unique workspace name without colons")
	}
	var err error
	w.Path, err = directory(w.Path)
	if err != nil {
		return err
	}
	for i, path := range w.Extra {
		w.Extra[i], err = directory(path)
		if err != nil {
			return err
		}
	}
	p.Workspaces = append(p.Workspaces, w)
	return nil
}

var tile = regexp.MustCompile(`^(?:[A-Z][0-9]|letter)$`)
var color = regexp.MustCompile(`^#[a-fA-F0-9]{6}$`)

func (p *profile) upsertBot(b Bot) (string, error) {
	b.Name = strings.TrimSpace(b.Name)
	if b.Name == "" || len([]rune(b.Name)) > 40 || len(b.BasePrompt) > 32768 {
		return "", errors.New("check bot name and base prompt")
	}
	if !tile.MatchString(b.Mascot) || b.Avatar != "" && !tile.MatchString(b.Avatar) || b.Color != "" && !color.MatchString(b.Color) {
		return "", errors.New("invalid avatar")
	}
	if b.Image != "" {
		png, ok := strings.CutPrefix(b.Image, "data:image/png;base64,")
		if !ok || len(png) > 300000 {
			return "", errors.New("invalid avatar image")
		}
		data, err := base64.StdEncoding.DecodeString(png)
		if err != nil || !bytes.HasPrefix(data, []byte("\x89PNG\r\n\x1a\n")) {
			return "", errors.New("invalid PNG")
		}
	}
	if b.ID == "" {
		b.ID = uuid.NewString()
		p.Bots = append([]Bot{b}, p.Bots...)
	} else {
		existing := p.bot(b.ID)
		if existing == nil {
			return "", errors.New("bot no longer exists")
		}
		*existing = b
		for i := range p.Sessions {
			s := &p.Sessions[i]
			if s.Home && s.Owner == b.ID {
				s.Title = b.Name
			}
		}
	}
	return b.ID, nil
}
func (p *profile) deleteBot(id string) error {
	if p.bot(id) == nil {
		return errors.New("bot no longer exists")
	}
	p.Bots = slices.DeleteFunc(p.Bots, func(b Bot) bool { return b.ID == id })
	for i := range p.Sessions {
		s := &p.Sessions[i]
		if s.Owner == id {
			s.Owner = ""
			s.Home = false
		}
	}
	return nil
}
func (p *profile) reorder(ids []string) error {
	byID := make(map[string]Session, len(ids))
	var workspace string
	for _, id := range ids {
		s := p.find(id)
		if s == nil || s.Owner != "" || s.Archived || s.DockOf != "" || workspace != "" && s.Workspace != workspace {
			return errors.New("sessions changed; retry the move")
		}
		byID[id] = *s
		workspace = s.Workspace
	}
	if len(ids) != len(byID) {
		return errors.New("duplicate session")
	}
	for i, s := range p.Sessions {
		if _, ok := byID[s.ID]; ok {
			p.Sessions[i] = byID[ids[0]]
			ids = ids[1:]
		}
	}
	return nil
}

func readSettings(path string) (string, error) {
	data, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return "", nil
	}
	return string(data), err
}

func validSettings(text string) bool {
	var cfg map[string]any
	return len(text) < 256*1024 && json.Unmarshal(jsonc.ToJSON([]byte(text)), &cfg) == nil && cfg != nil
}
