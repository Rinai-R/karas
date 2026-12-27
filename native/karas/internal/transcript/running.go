package transcript

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"strconv"
	"strings"
	"time"
)

var heldID = regexp.MustCompile(`(?i)([a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12})\.jsonl$`)

// ReadRunning follows an existing agent, including resumed sessions older than the PTY.
// Never attribute a transcript using the working directory or modification time alone.
func ReadRunning(ctx context.Context, agent, cwd string, pid int) (*Page, error) {
	key, err := runningLog(ctx, agent, cwd, pid)
	if err != nil || key.file == "" {
		return nil, err
	}
	return readFile(key, liveState{})
}

// RunningOMPFile checks open file ownership without parsing other terminals' transcripts.
func RunningOMPFile(ctx context.Context, cwd string, pid int) string {
	key, _ := runningLog(ctx, "omp", cwd, pid)
	return key.file
}

func runningLog(ctx context.Context, agent, cwd string, pid int) (binding, error) {
	if pid <= 0 || !filepath.IsAbs(cwd) {
		return binding{}, nil
	}
	home, err := os.UserHomeDir()
	if err != nil {
		return binding{}, err
	}
	var root string
	switch agent {
	case "omp", "pi":
		root = os.Getenv("PI_CODING_AGENT_DIR")
		if root == "" {
			root = filepath.Join(home, "."+agent, "agent")
		}
		root = filepath.Join(root, "sessions")
	case "codex":
		root = os.Getenv("CODEX_HOME")
		if root == "" {
			root = filepath.Join(home, ".codex")
		}
		root = filepath.Join(root, "sessions")
	case "claude":
		root = os.Getenv("CLAUDE_CONFIG_DIR")
		if root == "" {
			root = filepath.Join(home, ".claude")
		}
		root = filepath.Join(root, "projects")
	default:
		return binding{}, nil
	}
	if real, err := filepath.EvalSymlinks(root); err == nil {
		root = real
	}
	key := binding{agent: agent, cwd: cwd}
	for _, file := range openLogs(ctx, pid) {
		rel, err := filepath.Rel(root, file)
		if err != nil || !filepath.IsLocal(rel) {
			continue
		}
		parts := strings.Split(filepath.ToSlash(rel), "/")
		if agent == "codex" {
			if len(parts) != 4 || !strings.HasPrefix(parts[3], "rollout-") {
				continue
			}
		} else if len(parts) != 2 {
			continue
		}
		m := heldID.FindStringSubmatch(filepath.Base(file))
		if m == nil {
			continue
		}
		if key.file != "" && key.file != file {
			return binding{}, nil
		}
		key.file, key.id = file, m[1]
	}
	return key, nil
}

func openLogs(ctx context.Context, pid int) []string {
	var logs []string
	if runtime.GOOS == "linux" {
		dir := filepath.Join("/proc", strconv.Itoa(pid), "fd")
		files, _ := os.ReadDir(dir)
		for _, fd := range files {
			file, err := os.Readlink(filepath.Join(dir, fd.Name()))
			if err == nil && strings.HasSuffix(file, ".jsonl") {
				logs = append(logs, file)
			}
		}
	} else if runtime.GOOS == "darwin" {
		ctx, cancel := context.WithTimeout(ctx, time.Second)
		defer cancel()
		out, err := exec.CommandContext(ctx, "/usr/sbin/lsof", "-nP", "-a", "-p", strconv.Itoa(pid), "-F0an").Output()
		if err != nil {
			return nil
		}
		writable := false
		for field := range strings.SplitSeq(string(out), "\x00") {
			field = strings.TrimPrefix(field, "\n")
			switch {
			case strings.HasPrefix(field, "a"):
				writable = field == "aw" || field == "au"
			case writable && strings.HasPrefix(field, "n/") && strings.HasSuffix(field, ".jsonl"):
				logs = append(logs, field[1:])
			}
		}
	}
	return logs
}
