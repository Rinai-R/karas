// Package transcript reads only records bound to an agent launched by Karas.
package transcript

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"time"
	"unicode/utf16"
)

var launchID = regexp.MustCompile(`^[a-zA-Z0-9_-]+$`)

func Prepare(dir, id, agent, cwd string, liveExtension []byte) (args []string, source string, err error) {
	if !launchID.MatchString(id) || !filepath.IsAbs(cwd) {
		return nil, "", errors.New("invalid launch identity or working directory")
	}
	if agent == "claude" {
		config := os.Getenv("CLAUDE_CONFIG_DIR")
		if config == "" {
			home, err := os.UserHomeDir()
			if err != nil {
				return nil, "", err
			}
			config = filepath.Join(home, ".claude")
		}
		if resolved, err := filepath.EvalSymlinks(cwd); err == nil {
			cwd = resolved
		}
		path := filepath.Join(config, "projects", claudeProject(cwd), id+".jsonl")
		return []string{"--session-id", id}, path, nil
	}
	if agent != "pi" && agent != "omp" && agent != "codex" && agent != "opencode" {
		return nil, "", fmt.Errorf("unsupported transcript agent %q", agent)
	}
	base, err := filepath.Abs(filepath.Join(dir, "transcripts", agent))
	if err != nil {
		return nil, "", err
	}
	if err := os.MkdirAll(base, 0700); err != nil {
		return nil, "", err
	}
	source = filepath.Join(base, id)
	if err := os.Mkdir(source, 0700); err != nil {
		return nil, "", err
	}
	switch agent {
	case "pi", "omp":
		ext := filepath.Join(source, "live.ts")
		if err := os.WriteFile(ext, liveExtension, 0600); err != nil {
			return nil, "", err
		}
		args = []string{"--session-dir", source, "--extension", ext}
	case "codex":
		// The TUI logs its own thread ID. sqlite_home alone backfills unrelated threads.
		args = []string{"-c", "log_dir=" + strconv.Quote(source)}
	}
	return args, source, nil
}

func Env(source, agent string) []string {
	if agent == "opencode" && source != "" {
		return []string{"OPENCODE_DB=" + filepath.Join(source, "opencode.db")}
	}
	return nil
}

func claudeProject(cwd string) string {
	var b strings.Builder
	for _, c := range cwd {
		switch {
		case 'a' <= c && c <= 'z', 'A' <= c && c <= 'Z', '0' <= c && c <= '9':
			b.WriteByte(byte(c))
		default:
			for range utf16.RuneLen(c) {
				b.WriteByte('-')
			}
		}
	}
	return b.String()
}

func sameDir(a, b string) bool {
	if !filepath.IsAbs(a) || !filepath.IsAbs(b) {
		return false
	}
	if filepath.Clean(a) == filepath.Clean(b) {
		return true
	}
	x, err := os.Stat(a)
	if err != nil {
		return false
	}
	y, err := os.Stat(b)
	return err == nil && os.SameFile(x, y)
}

type liveState struct {
	Session struct{ File, ID, Cwd string }
	Pending *struct {
		Timestamp int64
		Text      string
		Content   json.RawMessage
	}
	Shell []json.RawMessage
}

func piSession(source, cwd string) (file, id string, live liveState, err error) {
	f, err := regular(filepath.Join(source, "live.json"))
	if err == nil {
		defer f.Close()
		if err = json.NewDecoder(io.LimitReader(f, 4<<20)).Decode(&live); err != nil {
			return "", "", live, err
		}
		s := live.Session
		if s.File == "" || filepath.Base(s.File) != s.File || !strings.HasSuffix(s.File, ".jsonl") || s.ID == "" || !sameDir(s.Cwd, cwd) {
			return "", "", live, nil
		}
		return filepath.Join(source, s.File), s.ID, live, nil
	}
	if !errors.Is(err, os.ErrNotExist) {
		return "", "", live, err
	}
	// Without extension support, only a unique root file in the new directory qualifies.
	entries, err := os.ReadDir(source)
	if err != nil {
		return "", "", live, err
	}
	for _, e := range entries {
		if e.Type().IsRegular() && strings.HasSuffix(e.Name(), ".jsonl") {
			if file != "" {
				return "", "", live, nil
			}
			file = filepath.Join(source, e.Name())
		}
	}
	return file, "", live, nil
}

var codexLoop = regexp.MustCompile(`^(\S+)\s+INFO session_loop\{thread_id=([a-f0-9-]{36})\}: codex_core(?:::[a-z_]+)*: new$`)

func codexSession(source string, createdMS int64) (file, id string, err error) {
	f, err := regular(filepath.Join(source, "codex-tui.log"))
	if err != nil {
		return "", "", err
	}
	defer f.Close()
	scan := bufio.NewScanner(f)
	scan.Buffer(nil, 4<<20)
	for scan.Scan() {
		m := codexLoop.FindSubmatch(scan.Bytes())
		if m == nil {
			continue
		}
		start, err := time.Parse(time.RFC3339Nano, string(m[1]))
		if err != nil || start.UnixMilli()+1000 < createdMS {
			continue
		}
		root := os.Getenv("CODEX_HOME")
		if root == "" {
			home, err := os.UserHomeDir()
			if err != nil {
				return "", "", err
			}
			root = filepath.Join(home, ".codex")
		}
		id = string(m[2])
		// Match only this launch's root rollout, never another process in the same cwd.
		for _, day := range []time.Time{start.Local(), start.Local().Add(-time.Minute), start.UTC()} {
			folder := filepath.Join(root, "sessions", day.Format("2006/01/02"))
			entries, err := os.ReadDir(folder)
			if err != nil && !errors.Is(err, os.ErrNotExist) {
				return "", "", err
			}
			for _, e := range entries {
				if e.Type().IsRegular() && strings.HasPrefix(e.Name(), "rollout-") && strings.HasSuffix(e.Name(), "-"+id+".jsonl") {
					return filepath.Join(folder, e.Name()), id, nil
				}
			}
		}
		return "", "", nil
	}
	return "", "", scan.Err()
}

func regular(path string) (*os.File, error) {
	st, err := os.Lstat(path)
	if err != nil {
		return nil, err
	}
	if !st.Mode().IsRegular() {
		return nil, errors.New("expected a regular transcript file")
	}
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	opened, err := f.Stat()
	if err != nil || !os.SameFile(opened, st) {
		f.Close()
		return nil, errors.New("transcript file changed during open")
	}
	return f, nil
}
