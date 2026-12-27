package app

import (
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"time"

	"github.com/yetone/alma/desktop-native/internal/herdr"
	"github.com/yetone/alma/desktop-native/internal/i18n"
)

// karasMode reports whether the binary is running as Karas native desktop.
func karasMode() bool {
	return os.Getenv("KARAS_NATIVE") == "1"
}

// KarasStartOnAgents ensures Karas opens directly on the live Herdr/Agents
// workbench on startup and selects the first active agent pane once discovered.
func (a *App) KarasStartOnAgents(matchTitle string) {
	a.update(func() {
		a.navigate("/agents")
	})
	go func() {
		deadline := time.Now().Add(6 * time.Second)
		want := strings.ToLower(strings.TrimSpace(matchTitle))
		for time.Now().Before(deadline) {
			opened := false
			a.update(func() {
				route := a.cvRoute()
				if route != "" && route != "/" && route != "/agents" && herdr.IsAgentsPath(route) {
					opened = true
					return
				}
				if !herdr.IsAgentsPath(route) {
					a.navigate("/agents")
				}
				if a.hds.reg == nil {
					return
				}
				st := a.hds.reg.Store(herdr.LocalHostID)
				if st == nil {
					return
				}
				snap := st.State().Snapshot
				var fallback string
				for _, pane := range snap.Panes {
					if pane.ID == "" {
						continue
					}
					if fallback == "" {
						fallback = pane.ID
					}
					if want != "" && strings.Contains(strings.ToLower(pane.Title+" "+pane.TurnTitle), want) {
						a.navigate(herdr.PaneRoute(herdr.LocalHostID, pane.ID))
						opened = true
						return
					}
				}
				if want == "" && fallback != "" {
					a.navigate(herdr.PaneRoute(herdr.LocalHostID, fallback))
					opened = true
				}
			})
			if opened {
				return
			}
			time.Sleep(120 * time.Millisecond)
		}
	}()
}

// KarasSwitchActiveToTerminal switches the currently selected Herdr pane to Terminal view.
func (a *App) KarasSwitchActiveToTerminal() {
	sel := a.hdcSelection()
	if sel == nil {
		return
	}
	_, ps := a.hdcSync(sel)
	a.hdcSetPaneMode(sel, ps, "screen", false)
	ps.shown = "screen"
}
// KarasInitLocale honors KARAS_LANG / system locale immediately before first paint.
func KarasInitLocale() {
	for _, k := range []string{"KARAS_LANG", "LC_ALL", "LANG"} {
		v := strings.ToLower(strings.TrimSpace(os.Getenv(k)))
		if strings.HasPrefix(v, "zh") {
			i18n.SetLanguage("zh-CN")
			return
		}
		if strings.HasPrefix(v, "en") {
			i18n.SetLanguage("en")
			return
		}
	}
}

var (
	karasRelImgTagRe = regexp.MustCompile(`(?is)<img\b[^>]*\bsrc\s*=\s*["']([^"']+\.(?:png|jpe?g|gif|webp))["'][^>]*>`)
	karasRelImgMdRe  = regexp.MustCompile(`!\[[^\]]*\]\(([^)\s]+\.(?:png|jpe?g|gif|webp))\)`)
)

// karasRelativeImages extracts relative raster image paths (including agent-
// generated temp preview paths like "../../../var/folders/.../T/preview.png")
// and resolves them against paneCwd into clean absolute paths accepted by
// /api/herdr/file.
func karasRelativeImages(text, paneCwd string) []string {
	if paneCwd == "" || (!strings.Contains(text, "<img") && !strings.Contains(text, "![")) {
		return nil
	}
	seen := map[string]bool{}
	var out []string
	consider := func(raw string) {
		raw = strings.TrimSpace(raw)
		if raw == "" || strings.HasPrefix(raw, "/") || strings.HasPrefix(raw, "~/") || strings.Contains(raw, "://") || strings.HasPrefix(raw, "data:") {
			return
		}
		abs := filepath.Clean(filepath.Join(paneCwd, filepath.FromSlash(raw)))
		if !filepath.IsAbs(abs) || seen[abs] {
			return
		}
		seen[abs] = true
		out = append(out, abs)
	}
	for _, m := range karasRelImgTagRe.FindAllStringSubmatch(text, -1) {
		if len(m) >= 2 {
			consider(m[1])
		}
	}
	for _, m := range karasRelImgMdRe.FindAllStringSubmatch(text, -1) {
		if len(m) >= 2 {
			consider(m[1])
		}
	}
	return out
}
