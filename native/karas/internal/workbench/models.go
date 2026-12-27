package workbench

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/hc"
)

// Alma's agent_models.go and model_switch.go use the CLI's own catalog and slash commands.
var modelID = regexp.MustCompile(`^[[:alnum:]_][[:alnum:]_./:+@\[\]-]{0,239}$`)

func agentModels(ctx context.Context, agent string) ([]string, error) {
	var models []string
	add := func(id string) {
		if modelID.MatchString(id) {
			models = append(models, id)
		}
	}
	switch agent {
	case "omp":
		out, err := exec.CommandContext(ctx, "omp", "models", "--json", "--no-extensions").Output()
		if err != nil {
			return nil, err
		}
		var list struct {
			Models []struct{ Selector, Kind string }
		}
		if err := json.Unmarshal(out, &list); err != nil {
			return nil, err
		}
		for _, model := range list.Models {
			if model.Kind == "chat" || model.Kind == "" {
				add(model.Selector)
			}
		}
	case "Codex":
		home := os.Getenv("CODEX_HOME")
		if home == "" {
			user, err := os.UserHomeDir()
			if err != nil {
				return nil, err
			}
			home = filepath.Join(user, ".codex")
		}
		data, err := os.ReadFile(filepath.Join(home, "models_cache.json"))
		if os.IsNotExist(err) {
			return nil, nil
		}
		if err != nil {
			return nil, err
		}
		var list struct {
			Models []struct{ Slug, Visibility string }
		}
		if err := json.Unmarshal(data, &list); err != nil {
			return nil, err
		}
		for _, model := range list.Models {
			if model.Visibility == "list" || model.Visibility == "" {
				add(model.Slug)
			}
		}
	case "Claude":
		models = []string{"opus", "sonnet", "haiku", "opusplan", "opus[1m]", "sonnet[1m]"}
	case "pi":
		out, err := exec.CommandContext(ctx, "pi", "--list-models").Output()
		if err != nil {
			return nil, err
		}
		for line := range strings.Lines(string(out)) {
			fields := strings.Fields(line)
			if len(fields) >= 2 && fields[0] != "provider" {
				add(fields[0] + "/" + fields[1])
			}
		}
	}
	return models, nil
}

func (h *Host) switchModel(ctx context.Context, s Session, t hc.Terminal, a args) (bool, error) {
	if !modelID.MatchString(a.Model) || a.Agent != s.Agent || t.State != "live" || s.Archived || s.Created != a.Created {
		return false, errors.New("model or session is no longer available")
	}
	var command string
	switch s.Agent {
	case "omp":
		command = "/switch "
	case "Claude", "Codex", "pi":
		command = "/model "
	default:
		return false, errors.New("use the agent's terminal to change models")
	}
	q, _, err := h.prompt(ctx, s)
	if err != nil || q != nil || t.Status == "blocked" || t.Status == "working" {
		return false, errors.New("wait for the agent to become idle before switching models")
	}
	page, live, _, err := h.chatSource(ctx, s)
	if err != nil || live.State != "live" || foregroundPID(live) != foregroundPID(t) ||
		live.Status == "blocked" || live.Status == "working" || page == nil || page.Session != a.Version || s.ResumeFile != "" && !page.ResumeActive {
		return false, errors.New("session changed or unavailable, check the terminal")
	}
	if n := len(page.Messages); n > 0 && page.Messages[n-1].Streaming {
		return false, errors.New("wait for the current response to finish")
	}
	if err := h.core.Send(ctx, s.Terminal, command+a.Model); err != nil {
		return false, err
	}
	return true, nil
}
