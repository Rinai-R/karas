package workbench

import (
	"encoding/base64"
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

func TestChatWorkspaceFiles(t *testing.T) {
	const pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII="
	data, err := base64.StdEncoding.DecodeString(pixel)
	if err != nil {
		t.Fatal(err)
	}
	outside := t.TempDir()
	folder := filepath.Join(outside, "project")
	if err := os.MkdirAll(filepath.Join(folder, "图"), 0700); err != nil {
		t.Fatal(err)
	}
	for path, raw := range map[string][]byte{
		"secret.png": data, "project/图/example.png": data, "project/not.png": []byte("<svg/>"),
	} {
		if err := os.WriteFile(filepath.Join(outside, path), raw, 0600); err != nil {
			t.Fatal(err)
		}
	}
	h := &Host{profile: profile{
		Workspaces: []Workspace{{Name: "shared", Path: folder}, {Name: "other", Path: outside}},
		Sessions:   []Session{{ID: "chat", Workspace: "shared"}, {ID: "private", Workspace: "shared", LocalOnly: true}},
	}}
	call := func(method, id, ws, path string, desktop bool) (any, error) {
		params, err := json.Marshal(args{ID: id, Workspace: ws, Path: path})
		if err != nil {
			t.Fatal(err)
		}
		return h.Call(t.Context(), method, params, desktop)
	}
	for _, desktop := range []bool{false, true} {
		value, err := call("chat.image", "chat", "other", "图/example.png", desktop)
		if err != nil || value != "data:image/png;base64,"+pixel {
			t.Fatal("image was not resolved against the chat workspace", err)
		}
		for _, path := range []string{"../secret.png", "secret.png", filepath.Join(outside, "secret.png"), "not.png", "https://example.com/file.png"} {
			if _, err := call("chat.image", "chat", "other", path, desktop); err == nil {
				t.Errorf("accepted image %q", path)
			}
		}
	}
	if _, err := call("chat.image", "private", "shared", "图/example.png", false); err == nil {
		t.Fatal("paired phone accessed a private chat")
	}
	if _, err := call("file.reveal", "chat", "shared", "图/example.png", false); err == nil {
		t.Fatal("paired phone triggered a desktop action")
	}
	if path, err := call("file.reveal", "", "shared", "图/example.png", true); err != nil || path != filepath.Join(folder, "图/example.png") {
		t.Fatal("wrong desktop file", path, err)
	}
	t.Run("symlink escape", func(t *testing.T) {
		if err := os.Symlink(outside, filepath.Join(folder, "escape")); err != nil {
			t.Skip(err)
		}
		for _, method := range []string{"file", "file.reveal", "chat.image"} {
			if _, err := call(method, "chat", "shared", "escape/secret.png", true); err == nil {
				t.Errorf("%s followed an outside symlink", method)
			}
		}
	})
}

func TestTempImageURLConfinement(t *testing.T) {
	const pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII="
	data, err := base64.StdEncoding.DecodeString(pixel)
	if err != nil {
		t.Fatal(err)
	}
	tmpSub := t.TempDir()
	img := filepath.Join(tmpSub, "preview.png")
	if err := os.WriteFile(img, data, 0600); err != nil {
		t.Fatal(err)
	}
	// Use a workspace path outside os.TempDir(), matching a real user project directory.
	wsDir, err := os.Getwd()
	if err != nil {
		t.Fatal(err)
	}
	rel, err := filepath.Rel(wsDir, img)
	if err != nil {
		t.Fatal(err)
	}
	h := &Host{profile: profile{
		Workspaces: []Workspace{{Name: "proj", Path: wsDir}},
		Sessions:   []Session{{ID: "chat", Workspace: "proj"}},
	}}
	body, err := json.Marshal(args{ID: "chat", Path: filepath.ToSlash(rel)})
	if err != nil {
		t.Fatal(err)
	}
	got, err := h.Call(t.Context(), "chat.image", body, true)
	if err != nil || got != "data:image/png;base64,"+pixel {
		t.Fatalf("expected temp preview image via Host.call, got %q, %v", got, err)
	}
	if _, err := tempImageURL(wsDir, "../README.md"); err == nil {
		t.Fatal("tempImageURL accepted non-temp relative path")
	}
	if _, err := tempImageURL(tmpSub, "preview.png"); err == nil {
		t.Fatal("tempImageURL relaxed confinement for a workspace already inside TempDir")
	}
}
