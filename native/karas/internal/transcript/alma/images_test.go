package alma

import (
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// The 1x1 attachment from Alma's pi_omp_test.go.
const pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII="
const pixelURL = "data:image/png;base64," + pixel

func imageRow(t *testing.T, line string) *jsonx.Object {
	t.Helper()
	raw, err := jsonx.Parse([]byte(line))
	if err != nil {
		t.Fatal(err)
	}
	return raw.(*jsonx.Object)
}

func TestImageMetadataAndDetachedToolResult(t *testing.T) {
	for _, tc := range []struct{ agent, user, call, result string }{
		{"omp",
			`{"type":"message","message":{"role":"user","content":[{"type":"image","mimeType":"image/png","data":"` + pixel + `"}]}}`,
			`{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"c","name":"read","arguments":{"path":"a.png"}}]}}`,
			`{"type":"message","message":{"role":"toolResult","toolCallId":"c","content":[{"type":"image","mimeType":"image/png","data":"` + pixel + `"}]}}`},
		{"claude",
			`{"type":"attachment","attachment":{"type":"queued_command","prompt":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"` + pixel + `"}}]}}`,
			`{"type":"assistant","message":{"content":[{"type":"tool_use","id":"c","name":"Read","input":{"file_path":"a.png"}}]}}`,
			`{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"c","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"` + pixel + `"}}]}]}}`},
		{"codex",
			`{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_image","image_url":"` + pixelURL + `"}]}}`,
			`{"type":"response_item","payload":{"type":"function_call","call_id":"c","name":"view_image","arguments":"{}"}}`,
			`{"type":"response_item","payload":{"type":"function_call_output","call_id":"c","output":[{"type":"input_image","image_url":"` + pixelURL + `"}]}}`},
	} {
		t.Run(tc.agent, func(t *testing.T) {
			p := NewDecoder(nil)
			var offset int64
			for _, row := range []string{tc.user, tc.call, tc.result} {
				p.SetOffset(offset)
				e := imageRow(t, row)
				switch tc.agent {
				case "omp":
					p.Pi(e)
				case "claude":
					p.Claude(e)
				case "codex":
					p.Codex(e, []byte(row))
				}
				offset += int64(len(row) + 1)
			}
			items := p.Items()
			if len(items) != 2 || len(items[0].Images) != 1 || items[1].Tool == nil {
				t.Fatal("lost user picture or tool")
			}
			id := items[0].Images[0].ID
			wantOffset := int64(len(tc.user) + len(tc.call) + 2)
			im := items[1].FindImage(id)
			if im == nil || im.Offset != wantOffset || im.data != "" || items[0].FindImage(id).data != "" {
				t.Fatalf("expected only a reference to the result row, got %+v", im)
			}
			meta, err := json.Marshal(items[1].Tool.JS())
			if err != nil || !strings.Contains(string(meta), `"result_images":[{"id":"`+id+`","mediaType":"image/png","offset":`) || strings.Contains(string(meta), pixel) {
				t.Fatalf("tool metadata %s: %v", meta, err)
			}
			file := filepath.Join(t.TempDir(), "session.jsonl")
			if err := os.WriteFile(file, []byte(tc.user+"\n"+tc.call+"\n"+tc.result+"\n"), 0600); err != nil {
				t.Fatal(err)
			}
			if url, err := im.DataURL(file, tc.agent); err != nil || url != pixelURL {
				t.Fatalf("image at offset %d: %v", im.Offset, err)
			}
			e := imageRow(t, tc.result)
			if FindRecordImage(e, tc.agent, wantOffset, "../bad.png") != nil || FindRecordImage(e, "unknown", wantOffset, id) != nil {
				t.Fatal("unbound image resolved")
			}
			if tc.agent == "claude" {
				e.Set("isMeta", true)
				if FindRecordImage(e, tc.agent, wantOffset, id) != nil {
					t.Fatal("hidden Claude result exposed")
				}
			}
		})
	}
}

func TestPrivateSessionPiBlob(t *testing.T) {
	agent := t.TempDir()
	t.Setenv("PI_CODING_AGENT_DIR", agent)
	raw, _ := base64.StdEncoding.DecodeString(pixel)
	sum := sha256.Sum256(raw)
	hash := hex.EncodeToString(sum[:])
	dir := filepath.Join(agent, "blobs")
	if err := os.Mkdir(dir, 0700); err != nil {
		t.Fatal(err)
	}
	file := filepath.Join(dir, hash)
	if err := os.WriteFile(file, raw, 0600); err != nil {
		t.Fatal(err)
	}
	record := imageRow(t, `{"type":"message","message":{"role":"user","content":[{"type":"image","mimeType":"image/png","data":"blob:sha256:`+hash+`"}]}}`)
	im := FindRecordImage(record, "omp", 0, hash[:32]+".png")
	if im == nil {
		t.Fatal("lost Pi blob")
	}
	session := filepath.Join(t.TempDir(), "job.jsonl")
	if url, err := im.DataURL(session, "omp"); err != nil || url != pixelURL {
		t.Fatal("private --session-dir lookup failed", err)
	}
	if err := os.WriteFile(file, append(raw, 1), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := im.DataURL(session, "omp"); err == nil {
		t.Fatal("accepted a different image under a stale hash")
	}
}

func TestWorkspaceImageBoundary(t *testing.T) {
	dir := t.TempDir()
	name := "96ad63eb-45de-4edb-8550-5af201bc89f0-screen shot.PNG"
	path := filepath.Join(dir, name)
	raw, _ := base64.StdEncoding.DecodeString(pixel)
	if err := os.WriteFile(path, raw, 0600); err != nil {
		t.Fatal(err)
	}
	text, images := UploadImages("look\n"+path, dir)
	if text != "look" || len(images) != 1 || images[0].MediaType != "image/png" {
		t.Fatal("lost uploaded image")
	}
	if url, err := UploadDataURL(dir, images[0].ID); err != nil || url != pixelURL {
		t.Fatal("upload lookup failed", err)
	}
	for _, id := range []string{"upload:../" + name, "upload:" + path, "upload:" + name + ".svg", name} {
		if _, err := UploadDataURL(dir, id); err == nil {
			t.Fatal("unsafe upload ID accepted", id)
		}
	}
	if err := os.WriteFile(path, []byte(`<svg onload="alert(1)"/>`), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := UploadDataURL(dir, images[0].ID); err == nil {
		t.Fatal("accepted a disguised SVG")
	}
}

func TestImageSymlinkBoundary(t *testing.T) {
	dir := t.TempDir()
	name := "pixel.png"
	if err := os.WriteFile(filepath.Join(dir, name), []byte("secret"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(name, filepath.Join(dir, "link.png")); err != nil {
		t.Skip(err)
	}
	if err := os.Symlink(dir, filepath.Join(dir, "blobs")); err != nil {
		t.Fatal(err)
	}
	if readImageFile(dir, "link.png") != nil || readImageFile(filepath.Join(dir, "blobs"), name) != nil {
		t.Fatal("followed an image symlink")
	}
}

func TestOnlyPublicThinkingSummaries(t *testing.T) {
	p := NewDecoder(nil)
	p.Pi(imageRow(t, `{"type":"message","message":{"role":"assistant","content":[{"type":"thinking","thinking":"hidden"},{"type":"thinking","thinking":"secret","summary":"First"},{"type":"thinking","redacted":true,"summary":"hidden"}]}}`))
	p.Claude(imageRow(t, `{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hidden","signature":"private"},{"type":"thinking","isSummary":true,"thinking":"Second"}]}}`))
	p.Codex(imageRow(t, `{"type":"response_item","payload":{"type":"reasoning","summary":[{"type":"summary_text","text":"Third"},{"private":true,"text":"hidden"}],"content":[{"text":"hidden"}]}}`), nil)
	items := p.Items()
	if len(items) != 3 || items[0].Text != "First" || items[1].Text != "Second" || items[2].Text != "Third" {
		t.Fatal("unexpected content in summaries")
	}
}
