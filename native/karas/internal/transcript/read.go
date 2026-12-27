package transcript

import (
	"bufio"
	"bytes"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma"
	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// A PID can be recycled or belong to a shell wrapper. Every supported launch
// has an explicit session ID or a newly created, private record directory.
func Read(source, agent, cwd string, createdMS int64) (*Page, error) {
	if source == "" || !filepath.IsAbs(source) || !filepath.IsAbs(cwd) {
		return nil, nil
	}
	var file, id string
	var live liveState
	var err error
	switch agent {
	case "omp", "pi":
		file, id, live, err = piSession(source, cwd)
	case "claude":
		file = source
		id = strings.TrimSuffix(filepath.Base(source), ".jsonl")
	case "codex":
		file, id, err = codexSession(source, createdMS)
	case "opencode":
		return openCode(filepath.Join(source, "opencode.db"), cwd, createdMS)
	default:
		return nil, nil
	}
	if errors.Is(err, os.ErrNotExist) || (file == "" && err == nil) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if agent == "pi" || agent == "omp" {
		// The extension can bind a file after its first read. Keep the same
		// reader and independently check the ID reported by the extension.
		return readBoundFile(binding{file, agent, "", cwd, createdMS}, live, id)
	}
	return readFile(binding{file, agent, id, cwd, createdMS}, live)
}

func readFile(key binding, live liveState) (*Page, error) {
	return readBoundFile(key, live, key.id)
}

func readBoundFile(key binding, live liveState, expectedID string) (*Page, error) {
	f, err := regular(key.file)
	if errors.Is(err, os.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	defer f.Close()
	state := cached(key)
	state.mu.Lock()
	defer state.mu.Unlock()
	if err := state.update(f); err != nil {
		return nil, err
	}
	if !state.identified {
		return nil, nil
	}
	if expectedID != "" && state.recordID != expectedID {
		return nil, errors.New("transcript does not belong to this launch")
	}
	return state.page(live), nil
}

type binding struct {
	file, agent, id, cwd string
	created              int64
}

var generation atomic.Uint64

type reader struct {
	mu sync.Mutex
	binding
	decoder    *alma.Decoder
	metadata   alma.Metadata
	lineOffset int64
	first      int64
	session    string
	recordID   string
	lastCheck  time.Time
	messages   []Message
	turns      []Turn
	assistant  int64
	identified bool
	info       os.FileInfo
	offset     int64
}

var readers = struct {
	sync.Mutex
	active []*reader
}{}

// Keep the most recently viewed transcripts, including in-flight tool calls.
func cached(key binding) *reader {
	readers.Lock()
	defer readers.Unlock()
	for i, r := range readers.active {
		if r.binding == key {
			copy(readers.active[1:i+1], readers.active[:i])
			readers.active[0] = r
			return r
		}
	}
	r := &reader{binding: key}
	if len(readers.active) < 8 {
		readers.active = append(readers.active, nil)
	}
	copy(readers.active[1:], readers.active)
	readers.active[0] = r
	return r
}

func transcriptLines(f *os.File, start, end int64) *bufio.Scanner {
	scan := bufio.NewScanner(io.NewSectionReader(f, start, end-start))
	scan.Buffer(nil, 32<<20)
	// A write may end in a partial UTF-8 or JSON sequence. Commit complete lines only.
	scan.Split(func(b []byte, atEOF bool) (int, []byte, error) {
		if i := bytes.IndexByte(b, '\n'); i >= 0 {
			return i + 1, b[:i], nil
		}
		return 0, nil, nil
	})
	return scan
}

func (r *reader) update(f *os.File) error {
	info, err := f.Stat()
	if err != nil {
		return err
	}
	if r.info != nil && os.SameFile(info, r.info) {
		if info.Size() == r.info.Size() && info.ModTime().Equal(r.info.ModTime()) {
			return nil
		}
		if info.Size() <= r.info.Size() {
			r.info = nil
		}
	} else {
		r.info = nil
	}
	if r.info == nil {
		r.first, r.recordID = 0, ""
		r.offset, r.identified, r.assistant = 0, false, 0
		r.metadata = alma.Metadata{}
		r.turns = nil
		r.session = strconv.FormatUint(generation.Add(1), 10)
		var jobFile func(string, string) string
		if r.agent == "claude" {
			jobFile = r.claudeOutput
		}
		r.decoder, r.messages = alma.NewDecoder(jobFile), nil
	}
	start := r.offset
	scan := transcriptLines(f, start, info.Size())
	for scan.Scan() {
		line := scan.Bytes()
		r.lineOffset = r.offset
		r.offset += int64(len(line)) + 1
		if raw, err := jsonx.Parse(line); err == nil {
			if e, ok := jsonx.AsObject(raw); ok && !r.accept(e, line) {
				r.info = nil
				return errors.New("transcript does not belong to this launch")
			}
			r.indexTurn()
		}
	}
	if err := scan.Err(); err != nil {
		r.info = nil
		return err
	}
	if r.identified && start != r.offset {
		r.messages = snapshot(r.decoder)
	}
	r.info = info
	return nil
}

func (r *reader) identify(id, cwd, timestamp string) bool {
	if id == "" || (r.id != "" && r.id != id) || !sameDir(r.cwd, cwd) {
		return false
	}
	if r.created > 0 && timestamp != "" {
		at, err := time.Parse(time.RFC3339Nano, timestamp)
		if err != nil || at.UnixMilli()+1000 < r.created {
			return false
		}
	}
	r.recordID = id
	r.identified = true
	return true
}

func (r *reader) accept(e *jsonx.Object, line []byte) bool {
	r.decoder.SetOffset(r.lineOffset)
	switch r.agent {
	case "pi", "omp":
		if e.Val("type") == "session" {
			if r.identified || !r.identify(str(e.Val("id")), str(e.Val("cwd")), str(e.Val("timestamp"))) {
				return false
			}
			r.first = r.offset
		}
		if r.identified {
			if m, ok := jsonx.AsObject(e.Val("message")); ok && m.Val("role") == "assistant" {
				if ts, ok := m.Val("timestamp").(float64); ok {
					r.assistant = max(r.assistant, int64(ts))
				}
			}
			r.decoder.Pi(e)
			if r.agent == "omp" {
				r.decoder.ObserveShell(e)
			}
		}
	case "codex":
		if e.Val("type") == "session_meta" {
			m, ok := jsonx.AsObject(e.Val("payload"))
			if !ok || m.Val("source") != nil && m.Val("source") != "cli" || !r.identify(str(m.Val("id")), str(m.Val("cwd")), str(m.Val("timestamp"))) {
				return false
			}
			r.first = r.offset
		}
		if r.identified {
			r.decoder.Codex(e, line)
		}
	case "claude":
		if e.Val("isSidechain") == true || e.Val("sessionId") != r.id {
			return true
		}
		if !r.identified {
			if e.Val("cwd") == nil {
				return true
			}
			if !r.identify(r.id, str(e.Val("cwd")), str(e.Val("timestamp"))) {
				return false
			}
			r.first = r.lineOffset
		}
		r.decoder.Claude(e)
	}
	if r.identified {
		r.metadata.Observe(r.agent, e)
	}
	return true
}

func (r *reader) claudeOutput(taskID, path string) string {
	if !launchID.MatchString(r.id) || !launchID.MatchString(taskID) || !filepath.IsAbs(path) {
		return ""
	}
	base := "claude"
	if uid := os.Getuid(); uid >= 0 {
		base += "-" + strconv.Itoa(uid)
	}
	// Match the requested path against a name derived from the verified launch.
	parts := []string{base, claudeProject(r.cwd), r.id, "tasks"}
	name := taskID + ".output"
	if filepath.Base(path) != name {
		return ""
	}
	for _, tmp := range []string{os.Getenv("CLAUDE_CODE_TMPDIR"), os.TempDir(), "/tmp"} {
		if !filepath.IsAbs(tmp) || filepath.Dir(path) != filepath.Join(tmp, filepath.Join(parts...)) {
			continue
		}
		root, err := os.OpenRoot(tmp)
		if err != nil {
			return ""
		}
		defer root.Close()
		for _, dir := range parts {
			info, err := root.Lstat(dir)
			if err != nil || !info.IsDir() {
				return ""
			}
			next, err := root.OpenRoot(dir)
			if err != nil {
				return ""
			}
			defer next.Close()
			root = next
		}
		info, err := root.Lstat(name)
		if err != nil || !info.Mode().IsRegular() {
			return ""
		}
		f, err := root.Open(name)
		if err != nil {
			return ""
		}
		defer f.Close()
		return alma.OutputTail(f)
	}
	return ""
}
