package workbench

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
	"github.com/Rinai-R/karas/native/karas/internal/transcript"
	"github.com/google/uuid"
)

type Host struct {
	ctx      context.Context
	cancel   context.CancelFunc
	dir      string
	name     string
	core     *hc.Client
	mu       sync.RWMutex
	profile  profile
	streamMu sync.Mutex
	streams  map[string]*stream
	relay    *relays
	history  func() (*ompHistory, error)
	live     []byte
	cards    openUICards
}

func Open(dir, cwd, bin string, relayProgram, liveExtension []byte) (*Host, error) {
	if err := os.MkdirAll(dir, 0700); err != nil {
		return nil, err
	}
	p, err := loadProfile(dir, cwd)
	if err != nil {
		return nil, err
	}
	ctx, cancel := context.WithCancel(context.Background())
	name, _ := os.Hostname()
	h := &Host{ctx: ctx, cancel: cancel, dir: dir, name: name, core: hc.New(bin), profile: p, streams: make(map[string]*stream)}
	h.live = liveExtension
	h.history = sync.OnceValues(func() (*ompHistory, error) { return readOMPHistory(dir) })
	h.relay = newRelays(h, relayProgram)
	return h, nil
}
func (h *Host) Close() {
	h.cancel()
	h.relay.close()
	h.dropStreams(func(*stream) bool { return true })
	h.core.Close()
}

type args struct {
	ID, Workspace, Title, Owner, Agent, Model, Effort, Text, Address, DockOf string
	Previous                                                                 string
	Home                                                                     bool
	Bot                                                                      Bot
	Folder                                                                   Workspace
	IDs                                                                      []string
	Index                                                                    int
	Fingerprint                                                              string
	Stream, Data                                                             string
	Seq                                                                      int64
	Offset                                                                   int64
	Created                                                                  int64
	Source                                                                   string
	Cols, Rows                                                               int
	Display                                                                  *hc.Display
	Path, Name, Version                                                      string
	Files                                                                    []string
	history                                                                  *ompRecord
	historyCwd                                                               string
}

var agentBins = map[string]string{"Claude": "claude", "Codex": "codex", "omp": "omp", "pi": "pi", "OpenCode": "opencode"}

func executable(agent string) (string, error) {
	bin := agentBins[agent]
	if agent == "Terminal" {
		bin = os.Getenv("SHELL")
		if runtime.GOOS == "windows" {
			bin = os.Getenv("COMSPEC")
			if bin == "" {
				bin = "cmd.exe"
			}
		} else if bin == "" {
			bin = "/bin/sh"
		}
	}
	if bin == "" {
		return "", errors.New("unsupported agent")
	}
	path, err := exec.LookPath(bin)
	if err != nil {
		return "", fmt.Errorf("%s is not installed or is missing from PATH", bin)
	}
	return path, nil
}
func capabilities() map[string]bool {
	out := map[string]bool{}
	for a := range agentBins {
		_, err := executable(a)
		out[a] = err == nil
	}
	return out
}

func (h *Host) snapshot() profile { h.mu.RLock(); defer h.mu.RUnlock(); return h.profile }
func (h *Host) update(change func(*profile) error) error {
	h.mu.Lock()
	defer h.mu.Unlock()
	p := h.profile.clone()
	if err := change(&p); err != nil {
		return err
	}
	if err := p.save(h.dir); err != nil {
		return err
	}
	h.profile = p
	return nil
}

func (h *Host) Call(ctx context.Context, method string, raw json.RawMessage, local bool) (any, error) {
	ctx, cancel := context.WithTimeout(ctx, 35*time.Second)
	defer cancel()
	if local && strings.HasPrefix(method, "relay.") {
		return h.relay.call(ctx, method[6:], raw)
	}
	var a args
	if len(raw) > 0 {
		if err := json.Unmarshal(raw, &a); err != nil {
			return nil, err
		}
	}
	if method == "term.open" || method == "term.resize" {
		if a.Cols < 2 || a.Cols > 600 || a.Rows < 1 || a.Rows > 300 {
			return nil, errors.New("terminal dimensions out of range")
		}
	}
	if strings.HasPrefix(method, "term.") && method != "term.open" && method != "term.history" {
		return h.streamCall(ctx, method, a, local)
	}
	if strings.HasPrefix(method, "history.") || strings.HasPrefix(a.ID, pastPrefix) && strings.HasPrefix(method, "chat.") {
		if !local {
			return nil, errors.New("history is available on the desktop only")
		}
		return h.historyCall(ctx, method, a)
	}
	if local {
		switch method {
		case "settings.get", "settings.versions":
			name := "settings.jsonc"
			if method == "settings.versions" {
				name = "settings-history.json"
			}
			return readSettings(filepath.Join(h.dir, name))
		case "settings.saveVersions":
			if len(a.Text) > 8<<20 || !json.Valid([]byte(a.Text)) {
				return nil, errors.New("invalid version history")
			}
			return true, writePrivate(filepath.Join(h.dir, "settings-history.json"), []byte(a.Text))
		case "settings.put":
			if !validSettings(a.Text) {
				return nil, errors.New("invalid JSONC settings")
			}
			path := filepath.Join(h.dir, "settings.jsonc")
			previous, err := readSettings(path)
			if err != nil {
				return nil, err
			}
			if previous != a.Previous {
				return nil, errors.New("settings.jsonc changed on disk. Reopen the editor to load the new version.")
			}
			return true, writePrivate(path, []byte(a.Text))
		case "workspace.add":
			return true, h.update(func(p *profile) error { return p.addWorkspace(a.Folder) })
		case "share":
			return true, h.share(ctx, a.ID)
		}
	}
	switch method {
	case "state":
		return h.state(ctx, local)
	case "models":
		return agentModels(ctx, a.Agent)
	case "start":
		return h.start(ctx, a, local)
	case "bot.save":
		var id string
		err := h.update(func(p *profile) error { var err error; id, err = p.upsertBot(a.Bot); return err })
		return id, err
	case "bot.delete":
		return true, h.update(func(p *profile) error { return p.deleteBot(a.ID) })
	case "reorder":
		return true, h.update(func(p *profile) error {
			if !local {
				for _, id := range a.IDs {
					if s := p.find(id); s == nil || s.LocalOnly {
						return errors.New("unknown session")
					}
				}
			}
			return p.reorder(a.IDs)
		})
	case "rename", "assign", "archive", "restore":
		return true, h.update(func(p *profile) error {
			s := p.find(a.ID)
			if s == nil || s.Home || s.LocalOnly && !local {
				return errors.New("unknown session")
			}
			switch method {
			case "rename":
				if strings.TrimSpace(a.Title) == "" || len(a.Title) > 512 {
					return errors.New("invalid title")
				}
				s.Title = strings.TrimSpace(a.Title)
			case "assign":
				if a.Owner != "" && p.bot(a.Owner) == nil {
					return errors.New("unknown bot")
				}
				s.Owner = a.Owner
			default:
				s.Archived = method == "archive"
			}
			return nil
		})
	case "delete":
		return true, h.remove(ctx, a.ID, local)
	case "file.reveal":
		if !local {
			return nil, errors.New("reveal files from the desktop")
		}
		return h.workspaceCall(ctx, method, a, local)
	case "files", "file", "changes", "diff", "commit", "upload", "outputs", "output":
		return h.workspaceCall(ctx, method, a, local)
	}
	p := h.snapshot()
	s := p.find(a.ID)
	if s == nil || s.LocalOnly && !local {
		return nil, errors.New("unknown session")
	}
	switch method {
	case "chat.image", "chat.before", "chat.agent", "chat.turns":
		if method == "chat.image" && a.Path != "" {
			a.Workspace = s.Workspace
			return h.workspaceCall(ctx, method, a, local)
		}
		return h.chatResource(ctx, *s, method, a)
	}
	t, err := h.terminal(ctx, *s)
	if err != nil {
		return nil, err
	}
	if s.Imported && t.State == "live" {
		resolved := *s
		resolved.Agent = externalAgent(t)
		s = &resolved
	}
	switch method {
	case "term.open":
		return h.attach(ctx, *s, a, local)
	case "term.history":
		return h.core.Read(ctx, t.ID, 120)
	case "openui.submit":
		return h.submitOpenUI(ctx, *s, a, local)
	case "model.switch":
		return h.switchModel(ctx, *s, t, a)
	case "send":
		if strings.TrimSpace(a.Text) == "" || len(a.Text) > 256*1024 || strings.ContainsAny(a.Text, "\x00\x1b") {
			return nil, errors.New("invalid message")
		}
		return true, h.core.Send(ctx, s.Terminal, a.Text)
	case "stop":
		return true, h.core.Interrupt(ctx, s.Terminal)
	case "answer":
		q, fp, err := h.prompt(ctx, *s)
		if err != nil {
			return nil, err
		}
		if q == nil || fp != a.Fingerprint || a.Index < 0 || a.Index >= len(q.Choices) {
			return nil, errors.New("the prompt changed; review it again")
		}
		keys := q.Keys(a.Index)
		if len(keys) == 0 {
			return nil, errors.New("answer this request in Terminal")
		}
		return true, h.core.Keys(ctx, s.Terminal, keys)
	default:
		return nil, errors.New("operation not available")
	}
}

func matches(t hc.Terminal, s Session) bool {
	if t.ID != s.Terminal || t.CreatedMS != s.Created {
		return false
	}
	return s.Imported || t.Labels["karas_session"] == s.ID
}
func (h *Host) terminal(ctx context.Context, s Session) (hc.Terminal, error) {
	ts, err := h.core.List(ctx)
	if err != nil {
		return hc.Terminal{}, err
	}
	for _, t := range ts {
		if matches(t, s) {
			return t, nil
		}
	}
	return hc.Terminal{}, errors.New("terminal no longer available")
}
func (h *Host) state(ctx context.Context, local bool) (any, error) {
	// A terminal launched while List is in flight may be missing from this snapshot.
	before := h.snapshot()
	terms, err := h.core.List(ctx)
	index := make(map[string]hc.Terminal, len(terms))
	for _, t := range terms {
		index[t.ID] = t
	}
	if err == nil {
		exited := before.exitedShells(index)
		h.mu.Lock()
		if len(exited) > 0 {
			p := h.profile.clone()
			p.forgetSessions(exited)
			if err = p.save(h.dir); err == nil {
				h.profile = p
			}
		}
		if local {
			h.profile = h.profile.discover(terms, index)
		}
		h.mu.Unlock()
		if len(exited) > 0 && err == nil {
			h.dropStreams(func(s *stream) bool { return exited[s.session] })
		}
	}
	p := h.snapshot()
	if !local {
		p = p.shared()
	}
	type summary struct {
		Session
		Status string `json:"status"`
		Live   bool   `json:"live"`
		Exit   *int   `json:"exitCode"`
	}
	rows := make([]summary, 0, len(p.Sessions))
	for _, s := range p.Sessions {
		t := index[s.Terminal]
		if !matches(t, s) {
			t = hc.Terminal{}
		}
		live := t.State == "live"
		if s.Imported {
			if live {
				s.Agent = externalAgent(t)
			}
			if s.Title == "" {
				s.Title = externalTitle(t, s)
			}
		}
		state := "settled"
		if live && (t.Status == "blocked" || t.Status == "working") {
			state = t.Status
		}
		s.Source, s.ResumeFile = "", ""
		rows = append(rows, summary{s, state, live, t.ExitCode})
	}
	warning := ""
	if err != nil {
		warning = err.Error()
	}
	return map[string]any{"profile": p.ID, "name": h.name, "workspaces": p.Workspaces, "sessions": rows, "bots": p.Bots, "available": capabilities(), "warning": warning}, nil
}
func (h *Host) prompt(ctx context.Context, s Session) (*transcript.Question, string, error) {
	screen, err := h.core.Read(ctx, s.Terminal, 0)
	if err != nil {
		return nil, "", err
	}
	return question(s, screen)
}
func question(s Session, screen string) (*transcript.Question, string, error) {
	q := transcript.Prompt(agentBins[s.Agent], screen)
	if q == nil {
		return nil, "", nil
	}
	raw, err := json.Marshal(q)
	if err != nil {
		return nil, "", err
	}
	q.Fingerprint = fmt.Sprintf("%x", sha256.Sum256(raw))
	return q, q.Fingerprint, nil
}
func (h *Host) start(ctx context.Context, a args, local bool) (string, error) {
	var result string
	err := h.update(func(p *profile) error {
		if a.history != nil {
			a.Workspace = p.localWorkspace(hc.Terminal{Cwd: a.historyCwd})
		}
		w := p.workspace(a.Workspace)
		if w == nil || w.LocalOnly && !local {
			return errors.New("unknown workspace")
		}
		parent := p.find(a.DockOf)
		if a.DockOf != "" && (parent == nil || parent.LocalOnly && !local || a.Agent != "Terminal") {
			return errors.New("invalid terminal panel")
		}
		b := p.bot(a.Owner)
		if (a.Owner != "" || a.Home) && b == nil {
			return errors.New("unknown bot")
		}
		if a.Home {
			for _, s := range p.Sessions {
				if s.Owner == a.Owner && s.Home {
					return errors.New("this bot already has a main session")
				}
			}
		}
		bin, err := executable(a.Agent)
		if err != nil {
			return err
		}
		if len(a.Model) > 240 || strings.HasPrefix(a.Model, "-") || strings.ContainsAny(a.Model, "\x00\r\n") || !slices.Contains([]string{"", "low", "medium", "high", "xhigh", "max"}, a.Effort) {
			return errors.New("invalid model settings")
		}
		s := Session{ID: uuid.NewString(), Agent: a.Agent, Owner: a.Owner, Home: a.Home, Workspace: w.Name, Title: a.Agent, Model: a.Model, Effort: a.Effort, DockOf: a.DockOf}
		s.LocalOnly = w.LocalOnly || parent != nil && parent.LocalOnly
		labels := map[string]string{"karas_profile": p.ID, "karas_session": s.ID}
		if row := a.history; row != nil {
			existing, err := row.existing(ctx, h.core, p, bin)
			if existing != "" || err != nil {
				result = existing
				return err
			}
			s.Title, s.LocalOnly, s.HistoryID, s.ResumeFile = row.Title, true, row.ID, row.log
			labels["karas_history"] = row.ID
		}
		argv := []string{bin}
		var env []string
		if s.Agent != "Terminal" {
			agent := agentBins[s.Agent]
			flags, source, err := transcript.Prepare(h.dir, s.ID, agent, w.Path, h.live)
			if err != nil {
				return err
			}
			s.Source = source
			env = transcript.Env(source, agent)
			argv = append(argv, flags...)
			if agent == "omp" {
				if s.ResumeFile != "" {
					argv = append(argv, "--resume", s.ResumeFile)
					env = append(env, "KARAS_OMP_RESUME="+s.ResumeFile)
				}
				for _, key := range []string{"OMP_SKIP_SETUP", "PI_CODING_AGENT_DIR"} {
					if v, ok := os.LookupEnv(key); ok {
						env = append(env, key+"="+v)
					}
				}
			}
			if s.Model != "" {
				argv = append(argv, "--model", s.Model)
			}
			if s.Effort != "" {
				switch agent {
				case "omp", "pi":
					argv = append(argv, "--thinking", s.Effort)
				case "codex":
					argv = append(argv, "-c", `model_reasoning_effort="`+s.Effort+`"`)
				case "claude":
					argv = append(argv, "--effort", s.Effort)
				}
			}
			if b != nil {
				s.BasePrompt = b.BasePrompt
			}
			if a.Home {
				s.Title = b.Name
			} else if msg := []rune(strings.TrimSpace(a.Text)); len(msg) > 0 {
				s.Title = string(msg[:min(60, len(msg))])
			}
			if len(a.Text) > 65536 || strings.ContainsAny(a.Text, "\x00\x1b") {
				return errors.New("invalid initial message")
			}
			text := a.Text
			if s.BasePrompt != "" {
				switch agent {
				case "omp", "pi", "claude":
					argv = append(argv, "--append-system-prompt", s.BasePrompt)
				case "codex":
					v, _ := json.Marshal(s.BasePrompt)
					argv = append(argv, "-c", "developer_instructions="+string(v))
				default:
					text = strings.TrimSpace(s.BasePrompt + "\n\n" + text)
				}
			}
			if text != "" {
				if agent == "opencode" {
					argv = append(argv, "--prompt", text)
				} else {
					if strings.HasPrefix(text, "-") || strings.HasPrefix(text, "@") {
						text = " " + text
					}
					argv = append(argv, text)
				}
			}
		}
		t, err := h.core.Run(ctx, w.Path, argv, labels, env...)
		if err != nil {
			return err
		}
		s.Terminal = t.ID
		s.Created = t.CreatedMS
		result = s.ID
		if s.Agent == "Terminal" {
			s.Title = "Terminal · " + s.Terminal
		}
		p.Sessions = append([]Session{s}, p.Sessions...)
		return nil
	})
	return result, err
}
func (h *Host) remove(ctx context.Context, id string, local bool) error {
	return h.update(func(p *profile) error {
		s := p.find(id)
		if s == nil || s.LocalOnly && !local {
			return errors.New("unknown session")
		}
		terms, err := h.core.List(ctx)
		if err != nil {
			return err
		}
		for _, t := range terms {
			if matches(t, *s) {
				if t.State == "live" {
					if err = h.core.Kill(ctx, t.ID); err != nil {
						return err
					}
				}
				if err = h.core.Remove(ctx, t.ID); err != nil {
					return err
				}
			}
		}
		h.dropStreams(func(v *stream) bool { return v.session == id })
		p.forgetSessions(map[string]bool{id: true})
		return nil
	})
}
