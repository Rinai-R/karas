package workbench

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"path/filepath"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
	"github.com/Rinai-R/karas/native/karas/internal/transcript"
)

// SessionSummary is a live or persisted conversation row returned by Host.State.
type SessionSummary struct {
	Session
	Status string `json:"status"`
	Live   bool   `json:"live"`
	Exit   *int   `json:"exitCode"`
}

// StateSnapshot is the typed host snapshot consumed by the native desktop UI.
type StateSnapshot struct {
	Profile    string           `json:"profile"`
	Name       string           `json:"name"`
	Workspaces []Workspace      `json:"workspaces"`
	Sessions   []SessionSummary `json:"sessions"`
	Bots       []Bot            `json:"bots"`
	Available  map[string]bool  `json:"available"`
	Warning    string           `json:"warning"`
}

// FileEntry represents a workspace file, folder, or git status row.
type FileEntry struct {
	Name   string `json:"name"`
	Dir    bool   `json:"dir"`
	Status string `json:"status,omitempty"`
}

// StartRequest launches a new agent or shell session.
type StartRequest struct {
	Workspace string
	Owner     string
	Home      bool
	Agent     string
	Model     string
	Effort    string
	DockOf    string
}

// AssetKind classifies a resolved session media resource.
type AssetKind int

const (
	AssetWorkspace AssetKind = iota + 1
	AssetTempPreview
	AssetTranscriptImage
	AssetUpload
)

// AssetData is a decoded read-only image payload ready for native GPU decoding.
type AssetData struct {
	Kind AssetKind
	MIME string
	Raw  []byte
}

// Dir returns the host profile directory.
func (h *Host) Dir() string { return h.dir }

// State returns a strongly typed host snapshot for the desktop UI.
func (h *Host) State(ctx context.Context) (StateSnapshot, error) {
	raw, err := h.state(ctx, true)
	if err != nil {
		return StateSnapshot{}, err
	}
	b, err := json.Marshal(raw)
	if err != nil {
		return StateSnapshot{}, err
	}
	var out StateSnapshot
	if err := json.Unmarshal(b, &out); err != nil {
		return StateSnapshot{}, err
	}
	return out, nil
}

// StartSession creates and starts a new managed Herdr Core session.
func (h *Host) StartSession(ctx context.Context, req StartRequest) (string, error) {
	return h.start(ctx, args{
		Workspace: req.Workspace,
		Owner:     req.Owner,
		Home:      req.Home,
		Agent:     req.Agent,
		Model:     req.Model,
		Effort:    req.Effort,
		DockOf:    req.DockOf,
	}, true)
}

// SendMessage sends user input text to a live session terminal.
func (h *Host) SendMessage(ctx context.Context, sessionID, text string) error {
	raw, err := json.Marshal(args{ID: sessionID, Text: text})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "send", raw, true)
	return err
}

// StopSession interrupts a running session.
func (h *Host) StopSession(ctx context.Context, sessionID string) error {
	raw, err := json.Marshal(args{ID: sessionID})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "stop", raw, true)
	return err
}

// AnswerPrompt answers a live approval/question prompt on a session.
func (h *Host) AnswerPrompt(ctx context.Context, sessionID, fingerprint string, index int) error {
	raw, err := json.Marshal(args{ID: sessionID, Fingerprint: fingerprint, Index: index})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "answer", raw, true)
	return err
}

// SubmitOpenUI performs an idempotent OpenUI card submission against a live session.
func (h *Host) SubmitOpenUI(ctx context.Context, sessionID, version string, offset int64, source, payload string) (string, error) {
	raw, err := json.Marshal(args{
		ID:      sessionID,
		Version: version,
		Offset:  offset,
		Source:  source,
		Text:    payload,
	})
	if err != nil {
		return "", err
	}
	res, err := h.Call(ctx, "openui.submit", raw, true)
	if err != nil {
		return "", err
	}
	if m, ok := res.(map[string]any); ok {
		if s, _ := m["result"].(string); s != "" {
			return s, nil
		}
	}
	s, _ := res.(string)
	return s, nil
}

// LoadOlder fetches the page of messages preceding offset.
func (h *Host) LoadOlder(ctx context.Context, sessionID, version string, offset int64) (*transcript.Page, error) {
	raw, err := json.Marshal(args{ID: sessionID, Version: version, Offset: offset})
	if err != nil {
		return nil, err
	}
	res, err := h.Call(ctx, "chat.before", raw, true)
	if err != nil {
		return nil, err
	}
	if p, ok := res.(*transcript.Page); ok {
		return p, nil
	}
	b, err := json.Marshal(res)
	if err != nil {
		return nil, err
	}
	var out transcript.Page
	return &out, json.Unmarshal(b, &out)
}

// LoadTurns returns the full conversation turn outline for the turn rail.
func (h *Host) LoadTurns(ctx context.Context, sessionID, version string) ([]transcript.Turn, error) {
	raw, err := json.Marshal(args{ID: sessionID, Version: version})
	if err != nil {
		return nil, err
	}
	res, err := h.Call(ctx, "chat.turns", raw, true)
	if err != nil {
		return nil, err
	}
	if turns, ok := res.([]transcript.Turn); ok {
		return turns, nil
	}
	b, err := json.Marshal(res)
	if err != nil {
		return nil, err
	}
	var out []transcript.Turn
	return out, json.Unmarshal(b, &out)
}

// ResolveSessionImage loads any session-scoped raster image (workspace relative,
// confined OS temp preview, upload:, or transcript attachment ID) through a
// single audited boundary and returns raw bytes + MIME for GPU decoding.
func (h *Host) ResolveSessionImage(ctx context.Context, sessionID, ref string, offset int64) (AssetData, error) {
	if ref == "" {
		return AssetData{}, errors.New("empty image reference")
	}
	var req args
	kind := AssetTranscriptImage
	switch {
	case strings.HasPrefix(ref, "upload:"):
		req = args{ID: sessionID, Data: ref}
		kind = AssetUpload
	case strings.HasPrefix(ref, "path:"):
		p := strings.TrimPrefix(ref, "path:")
		req = args{ID: sessionID, Path: p}
		if filepath.IsLocal(p) {
			kind = AssetWorkspace
		} else {
			kind = AssetTempPreview
		}
	default:
		// If ref looks like a file path or contains a path separator/image ext,
		// try workspace/temp path resolution first, else transcript image ID.
		lower := strings.ToLower(ref)
		isFile := strings.HasSuffix(lower, ".png") || strings.HasSuffix(lower, ".jpg") ||
			strings.HasSuffix(lower, ".jpeg") || strings.HasSuffix(lower, ".gif") ||
			strings.HasSuffix(lower, ".webp")
		if isFile {
			req = args{ID: sessionID, Path: ref}
			if filepath.IsLocal(ref) {
				kind = AssetWorkspace
			} else {
				kind = AssetTempPreview
			}
		} else {
			req = args{ID: sessionID, Data: ref, Offset: offset}
		}
	}
	rawArgs, err := json.Marshal(req)
	if err != nil {
		return AssetData{}, err
	}
	res, err := h.Call(ctx, "chat.image", rawArgs, true)
	if err != nil {
		return AssetData{}, err
	}
	dataURL, _ := res.(string)
	mime, payload, err := decodeDataURL(dataURL)
	if err != nil {
		return AssetData{}, err
	}
	return AssetData{Kind: kind, MIME: mime, Raw: payload}, nil
}

func decodeDataURL(u string) (mime string, raw []byte, err error) {
	if !strings.HasPrefix(u, "data:") {
		return "", nil, errors.New("invalid image data URL")
	}
	head, body, ok := strings.Cut(u[len("data:"):], ",")
	if !ok || !strings.HasSuffix(head, ";base64") {
		return "", nil, errors.New("unsupported image encoding")
	}
	mime = strings.TrimSuffix(head, ";base64")
	raw, err = base64.StdEncoding.DecodeString(body)
	if err != nil {
		return "", nil, err
	}
	return mime, raw, nil
}

// AttachTerminal opens a direct framed hc.Stream for the native GPU terminal widget.
func (h *Host) AttachTerminal(ctx context.Context, sessionID string, cols, rows int, display *hc.Display) (*hc.Stream, error) {
	p := h.snapshot()
	s := p.find(sessionID)
	if s == nil {
		return nil, errors.New("unknown session")
	}
	t, err := h.terminal(ctx, *s)
	if err != nil {
		return nil, err
	}
	return h.core.Attach(ctx, t.ID, cols, rows, display)
}

// Models returns the available model IDs for an agent CLI.
func (h *Host) Models(ctx context.Context, agent string) ([]string, error) {
	return agentModels(ctx, agent)
}

// SwitchModel changes the active model/effort of a live session.
func (h *Host) SwitchModel(ctx context.Context, sessionID, model, effort string) error {
	raw, err := json.Marshal(args{ID: sessionID, Model: model, Effort: effort})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "model.switch", raw, true)
	return err
}

// RenameSession renames a session.
func (h *Host) RenameSession(ctx context.Context, sessionID, title string) error {
	raw, err := json.Marshal(args{ID: sessionID, Title: title})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "rename", raw, true)
	return err
}

// ArchiveSession archives or restores a session.
func (h *Host) ArchiveSession(ctx context.Context, sessionID string, archive bool) error {
	method := "restore"
	if archive {
		method = "archive"
	}
	raw, err := json.Marshal(args{ID: sessionID})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, method, raw, true)
	return err
}

// DeleteSession terminates and deletes a session.
func (h *Host) DeleteSession(ctx context.Context, sessionID string) error {
	raw, err := json.Marshal(args{ID: sessionID})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "delete", raw, true)
	return err
}

// AddWorkspace registers a new workspace folder.
func (h *Host) AddWorkspace(ctx context.Context, name, path string) error {
	raw, err := json.Marshal(args{Folder: Workspace{Name: name, Path: path}})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "workspace.add", raw, true)
	return err
}

// ListFiles lists a workspace directory.
func (h *Host) ListFiles(ctx context.Context, workspace, relPath string) ([]FileEntry, error) {
	raw, err := json.Marshal(args{Workspace: workspace, Path: relPath})
	if err != nil {
		return nil, err
	}
	res, err := h.Call(ctx, "files", raw, true)
	if err != nil {
		return nil, err
	}
	b, err := json.Marshal(res)
	if err != nil {
		return nil, err
	}
	var out []FileEntry
	return out, json.Unmarshal(b, &out)
}

// ReadFile reads a text file inside a workspace.
func (h *Host) ReadFile(ctx context.Context, workspace, relPath string) (string, bool, error) {
	raw, err := json.Marshal(args{Workspace: workspace, Path: relPath})
	if err != nil {
		return "", false, err
	}
	res, err := h.Call(ctx, "file", raw, true)
	if err != nil {
		return "", false, err
	}
	if s, ok := res.(string); ok {
		return s, false, nil
	}
	if row, ok := res.(fileRow); ok && row.Status == "Binary file" {
		return "", true, nil
	}
	return "", false, errors.New("unsupported file entry")
}

// ListChanges returns git status rows for a workspace.
func (h *Host) ListChanges(ctx context.Context, workspace string) ([]FileEntry, error) {
	raw, err := json.Marshal(args{Workspace: workspace})
	if err != nil {
		return nil, err
	}
	res, err := h.Call(ctx, "changes", raw, true)
	if err != nil {
		return nil, err
	}
	b, err := json.Marshal(res)
	if err != nil {
		return nil, err
	}
	var out []FileEntry
	return out, json.Unmarshal(b, &out)
}

// ReadDiff returns the git diff for one path in a workspace.
func (h *Host) ReadDiff(ctx context.Context, workspace, relPath string) (string, error) {
	raw, err := json.Marshal(args{Workspace: workspace, Path: relPath})
	if err != nil {
		return "", err
	}
	res, err := h.Call(ctx, "diff", raw, true)
	if err != nil {
		return "", err
	}
	s, _ := res.(string)
	return s, nil
}

// CommitFiles commits selected files in a workspace.
func (h *Host) CommitFiles(ctx context.Context, workspace, message string, files []string) (string, error) {
	raw, err := json.Marshal(args{Workspace: workspace, Text: message, Files: files})
	if err != nil {
		return "", err
	}
	res, err := h.Call(ctx, "commit", raw, true)
	if err != nil {
		return "", err
	}
	s, _ := res.(string)
	return s, nil
}

// RevealPath resolves a confined file path for opening in Finder/Explorer.
func (h *Host) RevealPath(ctx context.Context, workspace, relPath string) (string, error) {
	raw, err := json.Marshal(args{Workspace: workspace, Path: relPath})
	if err != nil {
		return "", err
	}
	res, err := h.Call(ctx, "file.reveal", raw, true)
	if err != nil {
		return "", err
	}
	s, _ := res.(string)
	return s, nil
}

// ReadSettings loads settings.jsonc.
func (h *Host) ReadSettings(ctx context.Context) (string, error) {
	res, err := h.Call(ctx, "settings.get", nil, true)
	if err != nil {
		return "", err
	}
	s, _ := res.(string)
	return s, nil
}

// SaveSettings validates and saves settings.jsonc with optimistic concurrency.
func (h *Host) SaveSettings(ctx context.Context, text, previous string) error {
	raw, err := json.Marshal(args{Text: text, Previous: previous})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "settings.put", raw, true)
	return err
}

// ReadSettingsVersions loads settings-history.json.
func (h *Host) ReadSettingsVersions(ctx context.Context) (string, error) {
	res, err := h.Call(ctx, "settings.versions", nil, true)
	if err != nil {
		return "", err
	}
	s, _ := res.(string)
	return s, nil
}

// SaveSettingsVersions persists settings-history.json.
func (h *Host) SaveSettingsVersions(ctx context.Context, text string) error {
	raw, err := json.Marshal(args{Text: text})
	if err != nil {
		return err
	}
	_, err = h.Call(ctx, "settings.saveVersions", raw, true)
	return err
}

// ValidSettings reports whether text is valid JSONC settings.
func ValidSettings(text string) bool {
	return validSettings(text)
}
