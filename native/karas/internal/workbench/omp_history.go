package workbench

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
	"github.com/Rinai-R/karas/native/karas/internal/transcript"
)

const historyLink = "omp-history.json"
const pastPrefix = "past-omp-"

type ompLocation struct {
	Folder  string                           `json:"folder"`
	Cwd     string                           `json:"cwd"`
	Lark    []string                         `json:"lark,omitempty"`
	Origins map[string]transcript.OMPOrigins `json:"origins,omitempty"`
}

type ompRecord struct {
	transcript.OMPOrigins
	ID      string `json:"id"`
	Project string `json:"project"`
	Title   string `json:"title"`
	Time    string `json:"time"`
	Count   int    `json:"count"`
	Native  bool   `json:"native"`
	Lark    bool   `json:"lark,omitempty"`
	Active  string `json:"active,omitempty"`
	file    string
	log     string
}

type ompHistory struct {
	ompLocation
	rows []ompRecord
	byID map[string]int
}

var historyRow = regexp.MustCompile("^\\| ([0-9T:-]+) \\| `([^`]+)` \\| `([^`]+/[^/`]+_([a-f0-9-]{36})\\.md)` \\| ([0-9]+) \\| (.*) \\|$")

func loadOMPHistory(loc ompLocation) (*ompHistory, error) {
	root, err := os.OpenRoot(loc.Folder)
	if err != nil {
		return nil, err
	}
	defer root.Close()
	index, err := root.Open("INDEX.md")
	if err != nil {
		return nil, err
	}
	defer index.Close()
	agent := os.Getenv("PI_CODING_AGENT_DIR")
	if agent == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return nil, err
		}
		agent = filepath.Join(home, ".omp", "agent")
	}
	// Match only top-level OMP session files, never a child log or a path supplied by the index.
	native := make(map[string]string)
	sessions := filepath.Join(agent, "sessions")
	dirs, err := os.ReadDir(sessions)
	if err != nil && !os.IsNotExist(err) {
		return nil, err
	}
	for _, dir := range dirs {
		if !dir.IsDir() {
			continue
		}
		sub := filepath.Join(sessions, dir.Name())
		entries, err := os.ReadDir(sub)
		if err != nil {
			return nil, err
		}
		for _, file := range entries {
			if file.Type().IsRegular() && strings.HasSuffix(file.Name(), ".jsonl") {
				if _, exists := native[file.Name()]; exists {
					native[file.Name()] = ""
				} else {
					native[file.Name()] = filepath.Join(sub, file.Name())
				}
			}
		}
	}
	h := &ompHistory{ompLocation: loc, byID: make(map[string]int)}
	scan := bufio.NewScanner(index)
	for scan.Scan() {
		line := scan.Text()
		if !strings.HasPrefix(line, "| 20") {
			continue
		}
		m := historyRow.FindStringSubmatch(line)
		if m == nil || !fs.ValidPath(m[3]) || strings.ContainsAny(m[3], `\:`) || !strings.HasPrefix(m[3], m[2]+"/") {
			return nil, errors.New("invalid OMP archive entry")
		}
		id := pastPrefix + m[4]
		if _, exists := h.byID[id]; exists {
			return nil, errors.New("duplicate OMP archive ID")
		}
		count, err := strconv.Atoi(m[5])
		if err != nil {
			return nil, err
		}
		log := native[strings.TrimSuffix(filepath.Base(m[3]), ".md")+".jsonl"]
		h.byID[id] = len(h.rows)
		h.rows = append(h.rows, ompRecord{OMPOrigins: loc.Origins[id], ID: id, Project: m[2], Title: strings.ReplaceAll(m[6], `\|`, "|"), Time: m[1], Count: count, Native: log != "", file: m[3], log: log})
	}
	if err := scan.Err(); err != nil {
		return nil, err
	}
	if len(h.rows) == 0 {
		return nil, errors.New("no OMP sessions in INDEX.md")
	}
	for _, session := range loc.Lark {
		id := pastPrefix + session
		if i, ok := h.byID[id]; ok {
			h.rows[i].Lark = true
			continue
		}
		var file string
		for name, path := range native {
			if strings.HasSuffix(name, "_"+session+".jsonl") {
				if path == "" || file != "" {
					file = ""
					break
				}
				file = path
			}
		}
		if file == "" {
			continue
		}
		h.byID[id] = len(h.rows)
		h.rows = append(h.rows, ompRecord{ID: id, Native: true, Lark: true, log: file, Project: filepath.Base(loc.Cwd),
			Title: "Lark CLI · " + session, Time: strings.SplitN(filepath.Base(file), "T", 2)[0]})
	}
	return h, nil
}

// LinkOMPHistory records a local, read-only source. It never edits OMP files or starts agents.
func LinkOMPHistory(data, folder, cwd, chat string, sessions []string) (string, error) {
	folder, err := directory(folder)
	if err != nil {
		return "", err
	}
	cwd, err = directory(cwd)
	if err != nil {
		return "", err
	}
	loc := ompLocation{Folder: folder, Cwd: cwd, Lark: sessions}
	history, err := loadOMPHistory(loc)
	if err != nil {
		return "", err
	}
	if chat != "" && !regexp.MustCompile(`^oc_[a-zA-Z0-9_-]{32}$`).MatchString(chat) {
		return "", errors.New("invalid Feishu chat ID")
	}
	for _, session := range sessions {
		pos, ok := history.byID[pastPrefix+session]
		if !ok || !history.rows[pos].Native {
			return "", errors.New("no unique native OMP handoff session")
		}
		if page, err := transcript.ReadSavedOMP(history.rows[pos].log, cwd, session, ""); err != nil || page == nil {
			return "", errors.New("Lark handoff does not match the local OMP session and workspace")
		}
	}
	root, err := os.OpenRoot(folder)
	if err != nil {
		return "", err
	}
	defer root.Close()
	native, replies, mentions := 0, 0, 0
	loc.Origins = make(map[string]transcript.OMPOrigins)
	peer := []byte(chat)
	var buf []byte
	for _, row := range history.rows {
		if row.Native {
			native++
		}
		if row.file == "" {
			continue
		}
		f, err := root.Open(row.file)
		if err != nil {
			return "", err
		}
		buf, _, err = transcript.LoadOMPExport(f, strings.TrimPrefix(row.ID, pastPrefix), buf)
		f.Close()
		if err != nil {
			return "", err
		}
		origin := transcript.FindOMPOrigins(buf, peer)
		if len(origin.Replies) > 0 {
			replies++
		}
		if len(origin.Mentions) > 0 {
			mentions++
		}
		if origin.Router || origin.Inbox || len(origin.Mentions) > 0 {
			loc.Origins[row.ID] = origin
		}
	}
	if err := os.MkdirAll(data, 0700); err != nil {
		return "", err
	}
	b, err := json.Marshal(loc)
	if err != nil {
		return "", err
	}
	return fmt.Sprintf("Linked %d OMP sessions (%d native, %d text), %d with Feishu replies, %d referencing the selected chat", len(history.rows), native, len(history.rows)-native, replies, mentions), writePrivate(filepath.Join(data, historyLink), b)
}

// Match the file held by the foreground OMP process, never a title or directory alone.
func ompOwners(ctx context.Context, terms []hc.Terminal, p *profile) map[string]string {
	live := make(map[string]*hc.Terminal)
	for i := range terms {
		t := &terms[i]
		if t.State == "live" && externalAgent(*t) == "omp" {
			live[t.ID] = t
		}
	}
	owners := make(map[string]string)
	for i := range p.Sessions {
		s := &p.Sessions[i]
		t := live[s.Terminal]
		if !s.Imported || t == nil || !matches(*t, *s) {
			continue
		}
		file := transcript.RunningOMPFile(ctx, terminalFolder(*t), foregroundPID(*t))
		if file != "" {
			if _, duplicate := owners[file]; duplicate {
				owners[file] = ""
			} else {
				owners[file] = s.ID
			}
		}
	}
	return owners
}

func (h *Host) listOMPHistory(ctx context.Context, hist *ompHistory) []ompRecord {
	terms, err := h.core.List(ctx)
	if err != nil {
		return hist.rows
	}
	p := h.snapshot()
	owners := ompOwners(ctx, terms, &p)
	if len(owners) == 0 {
		return hist.rows
	}
	rows := append([]ompRecord(nil), hist.rows...)
	for i := range rows {
		rows[i].Active = owners[rows[i].log]
	}
	return rows
}

func readOMPHistory(dir string) (*ompHistory, error) {
	buf, err := os.ReadFile(filepath.Join(dir, historyLink))
	if os.IsNotExist(err) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	var loc ompLocation
	if err := json.Unmarshal(buf, &loc); err != nil {
		return nil, err
	}
	return loadOMPHistory(loc)
}

func (hist *ompHistory) page(row ompRecord, version string, before, target int64) (*transcript.Page, error) {
	id := strings.TrimPrefix(row.ID, pastPrefix)
	if row.Native {
		return transcript.ReadSavedOMP(row.log, hist.Cwd, id, "")
	}
	root, err := os.OpenRoot(hist.Folder)
	if err != nil {
		return nil, err
	}
	defer root.Close()
	f, err := root.Open(row.file)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	return transcript.ReadOMPExport(f, id, version, before, target)
}

func (h *Host) historyCall(ctx context.Context, method string, a args) (any, error) {
	hist, err := h.history()
	if err != nil {
		return nil, err
	}
	if method == "history.list" {
		if hist == nil {
			return []ompRecord{}, nil
		}
		return h.listOMPHistory(ctx, hist), nil
	}
	if hist == nil {
		return nil, errors.New("no OMP history linked")
	}
	pos, ok := hist.byID[a.ID]
	if !ok {
		return nil, errors.New("unknown history ID")
	}
	row := hist.rows[pos]
	var before, target int64
	if method == "history.at" {
		if row.Native || a.Offset <= 0 {
			return nil, errors.New("select a text export message")
		}
		target = a.Offset
	} else if method == "chat.before" {
		before = a.Offset
	}
	if method == "chat.image" && a.Path != "" {
		return nil, errors.New("workspace images are disabled in read-only history")
	}
	page, err := hist.page(row, a.Version, before, target)
	if method == "history.start" && a.Address != "" && (err != nil || page == nil) {
		return nil, errHistoryChanged
	}
	if err != nil {
		return nil, err
	}
	if page == nil {
		return nil, errors.New("OMP session is no longer available")
	}
	switch method {
	case "history.open", "history.at":
		return page.Latest(), nil
	case "chat.image":
		return page.Image(a.Offset, a.Data)
	case "chat.agent":
		return page.Subagent(a.Version, a.Data, a.Name)
	case "chat.before":
		if !row.Native {
			return page, nil
		}
		return page.Older(a.Version, a.Offset)
	case "history.start":
		terms, err := h.core.List(ctx)
		if err != nil {
			return nil, err
		}
		p := h.snapshot()
		var imports map[string]string
		if row.Native {
			imports = ompOwners(ctx, terms, &p)
		}
		if id, err := row.owner(terms, &p, imports, a.Address); id != "" || err != nil {
			return id, err
		}
		return h.start(ctx, args{Agent: "omp", history: &row, historyCwd: hist.Cwd}, true)
	}
	return nil, errors.New("unsupported history action")
}

var errHistoryChanged = errors.New("linked session changed, reopen Past chats to refresh")

// Open is bound to the session shown in the preview. Only Resume can fall
// through to a new launch when there is no current owner.
func (row *ompRecord) owner(terms []hc.Terminal, p *profile, imports map[string]string, expected string) (string, error) {
	if id, found := imports[row.log]; found {
		if id == "" || expected != "" && id != expected {
			return "", errHistoryChanged
		}
		return id, nil
	}
	var id string
	for i := range terms {
		t := &terms[i]
		if t.State != "live" || t.Labels["karas_history"] != row.ID {
			continue
		}
		s := p.find(t.Labels["karas_session"])
		if id != "" || s == nil || s.Imported || !matches(*t, *s) || expected != "" && s.ID != expected {
			return "", errHistoryChanged
		}
		if s.Agent != "omp" || s.HistoryID != row.ID || s.ResumeFile != row.log {
			return "", errHistoryChanged
		}
		if row.Native {
			// Herdr labels survive /new and /resume. Check the launch extension's
			// current binding before opening the terminal for a saved conversation.
			w := p.workspace(s.Workspace)
			if w == nil || s.Source == "" {
				return "", errHistoryChanged
			}
			page, err := transcript.ReadSavedOMP(row.log, w.Path, strings.TrimPrefix(row.ID, pastPrefix), s.Source)
			if err != nil || page == nil || !page.ResumeActive {
				return "", errHistoryChanged
			}
		}
		id = s.ID
	}
	if expected != "" && id == "" {
		return "", errHistoryChanged
	}
	return id, nil
}

func (row *ompRecord) existing(ctx context.Context, core *hc.Client, p *profile, bin string) (string, error) {
	terms, err := core.List(ctx)
	if err != nil {
		return "", err
	}
	// Recheck under the profile lock in case another request just launched it.
	if id, err := row.owner(terms, p, nil, ""); id != "" || err != nil {
		return id, err
	}
	if row.Native {
		out, err := exec.CommandContext(ctx, bin, "session", "lease", "--json", "--", strings.TrimPrefix(row.ID, pastPrefix)).Output()
		var lease struct{ Held, Unknown []string }
		if err != nil || json.Unmarshal(out, &lease) != nil || lease.Held == nil || lease.Unknown == nil || len(lease.Held)+len(lease.Unknown) != 0 {
			return "", errors.New("OMP session already in use or its lease could not be checked")
		}
	}
	return "", nil
}
