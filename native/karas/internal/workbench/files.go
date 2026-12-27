package workbench

import (
	"bytes"
	"context"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"unicode/utf8"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma"
	"github.com/google/uuid"
)

const fileLimit = 512 * 1024

func git(ctx context.Context, root string, argv ...string) (string, error) {
	cmd := exec.CommandContext(ctx, "git", append([]string{"--literal-pathspecs", "--no-optional-locks", "-C", root}, argv...)...)
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return "", err
	}
	if err = cmd.Start(); err != nil {
		return "", err
	}
	data, err := io.ReadAll(io.LimitReader(stdout, fileLimit+1))
	stdout.Close()
	result := cmd.Wait()
	if err != nil {
		return "", err
	}
	if len(data) > fileLimit {
		return "", errors.New("Git output exceeds 512 KiB")
	}
	if result != nil {
		return "", fmt.Errorf("git: %s (%w)", strings.TrimSpace(stderr.String()), result)
	}
	return string(data), nil
}

type fileRow struct {
	Name   string `json:"name"`
	Dir    bool   `json:"dir"`
	Status string `json:"status,omitempty"`
}

func (h *Host) workspaceCall(ctx context.Context, method string, a args, local bool) (any, error) {
	w := h.snapshot().workspace(a.Workspace)
	if w == nil || w.LocalOnly && !local {
		return nil, errors.New("unknown workspace")
	}
	dir := w.Path
	if method == "upload" || method == "outputs" || method == "output" {
		dir = filepath.Join(h.dir, "uploads", uuid.NewSHA1(uuid.NameSpaceURL, []byte(dir)).String())
		if err := os.MkdirAll(dir, 0700); err != nil {
			return nil, err
		}
	}
	if a.Path == "" {
		a.Path = "."
	}
	if !filepath.IsLocal(a.Path) {
		if method == "chat.image" {
			return tempImageURL(dir, a.Path)
		}
		return nil, errors.New("path must stay inside the workspace")
	}
	switch method {
	case "changes":
		status, err := git(ctx, dir, "status", "--porcelain=v1", "-z", "--no-renames", "-uall", "--", ".")
		if err != nil {
			return nil, err
		}
		prefix, err := git(ctx, dir, "rev-parse", "--show-prefix")
		if err != nil {
			return nil, err
		}
		out := []fileRow{}
		for _, line := range strings.Split(status, "\x00") {
			if len(line) > 3 {
				out = append(out, fileRow{Name: strings.TrimPrefix(line[3:], strings.TrimSuffix(prefix, "\n")), Status: line[:2]})
			}
		}
		return out, nil
	case "diff":
		return git(ctx, dir, "diff", "--no-ext-diff", "--no-textconv", "HEAD", "--", a.Path)
	case "commit":
		if !local {
			return nil, errors.New("commit from the desktop")
		}
		if len(a.Files) == 0 || strings.TrimSpace(a.Text) == "" {
			return nil, errors.New("select files and enter a commit message")
		}
		for _, file := range a.Files {
			if !filepath.IsLocal(file) || file == "." {
				return nil, errors.New("invalid commit path")
			}
		}
		return git(ctx, dir, append([]string{"commit", "--only", "-m", a.Text, "--"}, a.Files...)...)
	case "upload":
		if filepath.Base(a.Name) != a.Name || !filepath.IsLocal(a.Name) || len(a.Name) > 180 || len(a.Data) > 8<<20 {
			return nil, errors.New("invalid attachment or over 6 MiB")
		}
		data, err := base64.StdEncoding.DecodeString(a.Data)
		if err != nil {
			return nil, err
		}
		name := filepath.Join(dir, uuid.NewString()+"-"+a.Name)
		if err := writePrivate(name, data); err != nil {
			return nil, err
		}
		return name, nil
	}
	root, err := os.OpenRoot(dir)
	if err != nil {
		return nil, err
	}
	defer root.Close()
	if method == "chat.image" {
		return alma.WorkspaceImageURL(root, a.Path)
	}
	if method == "file" || method == "file.reveal" {
		info, err := root.Stat(a.Path)
		if err != nil {
			return nil, err
		}
		if info.IsDir() {
			return fileRow{Name: info.Name(), Dir: true}, nil
		}
		if !info.Mode().IsRegular() {
			return nil, errors.New("not a regular file")
		}
		if method == "file.reveal" {
			return filepath.Join(dir, a.Path), nil
		}
		if info.Size() > fileLimit {
			return fileRow{Name: info.Name(), Status: "Over 512 KiB"}, nil
		}
	}
	f, err := root.Open(a.Path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	if method == "file" || method == "output" {
		info, err := f.Stat()
		if err != nil {
			return nil, err
		}
		if !info.Mode().IsRegular() || info.Size() > fileLimit {
			return nil, errors.New("select a text file under 512 KiB")
		}
		data, err := io.ReadAll(io.LimitReader(f, fileLimit))
		if err != nil {
			return nil, err
		}
		if !utf8.Valid(data) || bytes.Contains(data, []byte{0}) {
			if method == "file" {
				return fileRow{Name: info.Name(), Status: "Binary file"}, nil
			}
			return nil, errors.New("binary file")
		}
		return string(data), nil
	}
	entries, err := f.ReadDir(2000)
	if err != nil && !errors.Is(err, io.EOF) {
		return nil, err
	}
	out := make([]fileRow, 0, len(entries))
	for _, e := range entries {
		if e.Name() != ".git" && e.Type()&os.ModeSymlink == 0 {
			out = append(out, fileRow{Name: e.Name(), Dir: e.IsDir()})
		}
	}
	slices.SortFunc(out, func(a, b fileRow) int {
		if a.Dir != b.Dir {
			if a.Dir {
				return -1
			}
			return 1
		}
		return strings.Compare(a.Name, b.Name)
	})
	return out, nil
}

// tempImageURL serves raster preview images written to the OS temp directory
// (for example macOS $TMPDIR /var/folders/.../T/ or /tmp) when the chat workspace
// itself is outside the temp tree, while keeping arbitrary host files inaccessible.
func tempImageURL(workspaceDir, raw string) (string, error) {
	if raw == "" || strings.ContainsAny(raw, "\x00\\") {
		return "", errors.New("invalid image path")
	}
	target := raw
	if !filepath.IsAbs(target) {
		target = filepath.Join(workspaceDir, target)
	}
	resolved, err := filepath.EvalSymlinks(filepath.Clean(target))
	if err != nil {
		return "", err
	}
	wsReal, _ := filepath.EvalSymlinks(workspaceDir)
	for _, base := range []string{os.TempDir(), "/tmp"} {
		if base == "" {
			continue
		}
		tmpReal, err := filepath.EvalSymlinks(base)
		if err != nil {
			continue
		}
		// Never relax confinement when the workspace itself lives inside the temp tree.
		if wsReal != "" {
			if relWS, err := filepath.Rel(tmpReal, wsReal); err == nil && relWS != ".." && !strings.HasPrefix(relWS, ".."+string(filepath.Separator)) {
				continue
			}
		}
		rel, err := filepath.Rel(tmpReal, resolved)
		if err != nil || rel == "." || rel == ".." || strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
			continue
		}
		tmpRoot, err := os.OpenRoot(tmpReal)
		if err != nil {
			continue
		}
		defer tmpRoot.Close()
		return alma.WorkspaceImageURL(tmpRoot, filepath.ToSlash(rel))
	}
	return "", errors.New("image path outside workspace")
}
