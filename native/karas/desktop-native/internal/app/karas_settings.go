package app

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/egoist/mygo/ui"
	"github.com/egoist/mygo/ui/editor"

	"github.com/yetone/alma/desktop-native/internal/i18n"
	"github.com/yetone/alma/desktop-native/internal/theme"
)

// Native mygo/ui implementation of Karas's original Settings suite:
// Home (Appearance / Theme / Language / Remote / Dictation / Shortcuts / settings.jsonc / About)
// + 7-theme swatch picker + Shortcuts + Voice + Remote + About/Licenses
// + live-validated settings.jsonc editor with Format, Restore Defaults, and Version History preview/restore.

type karasThemePreset struct {
	ID         string
	Name       string
	Light      bool
	Background string
	Swatches   [5]string
	AlmaTheme  string // "light", "dark", "soft-dark"
}

var karasThemePresets = []karasThemePreset{
	{ID: "herdr", Name: "Herdr", Background: "#1a1a1e", Swatches: [5]string{"#6aa6ff", "#c792ea", "#e5b567", "#58c98a", "#f07178"}, AlmaTheme: "dark"},
	{ID: "catppuccin-mocha", Name: "Catppuccin Mocha", Background: "#1e1e2e", Swatches: [5]string{"#89b4fa", "#f5c2e7", "#f9e2af", "#a6e3a1", "#f38ba8"}, AlmaTheme: "soft-dark"},
	{ID: "graphite", Name: "Graphite", Background: "#17191d", Swatches: [5]string{"#96b2d7", "#b5a2ce", "#d8be87", "#a6bd91", "#dc8c95"}, AlmaTheme: "dark"},
	{ID: "ink", Name: "Ink", Background: "#14161a", Swatches: [5]string{"#7aa2f7", "#bb9af7", "#e0af68", "#9ece6a", "#f7768e"}, AlmaTheme: "dark"},
	{ID: "moss", Name: "Moss", Background: "#181d1a", Swatches: [5]string{"#7eb3c9", "#b79ad9", "#d4b472", "#8bc48a", "#db7f88"}, AlmaTheme: "soft-dark"},
	{ID: "atom-one-dark", Name: "Atom One Dark", Background: "#21252b", Swatches: [5]string{"#61afef", "#c678dd", "#e5c07b", "#98c379", "#e06c75"}, AlmaTheme: "soft-dark"},
	{ID: "paper", Name: "Paper", Light: true, Background: "#ffffff", Swatches: [5]string{"#4078f2", "#a626a4", "#c18401", "#50a14f", "#e45649"}, AlmaTheme: "light"},
}

type karasQuickConfig struct {
	Appearance string `json:"appearance"`
	Theme      string `json:"theme"`
	Window     struct {
		Material string  `json:"material"` // "none" | "sidebar" | "frosted" | "glass" | "glass-clear"
		Opacity  float64 `json:"opacity"`  // 0.35 – 1.00
	} `json:"window"`
	UI struct {
		Font     string `json:"font"`
		FontSize int    `json:"fontSize"`
	} `json:"ui"`
	Sidebar struct {
		Width int `json:"width"`
	} `json:"sidebar"`
	Terminal struct {
		Font       string  `json:"font"`
		FontSize   int     `json:"fontSize"`
		LineHeight float64 `json:"lineHeight"`
		FontWeight int     `json:"fontWeight"`
	} `json:"terminal"`
	PaneGap int `json:"paneGap"`
	Voice   struct {
		Enabled  bool   `json:"enabled"`
		Language string `json:"language"`
		Mode     string `json:"mode"`
	} `json:"voice"`
}

func karasDefaultConfig() karasQuickConfig {
	var c karasQuickConfig
	c.Appearance = "dark"
	c.Theme = "herdr"
	c.Window.Material = "none"
	c.Window.Opacity = 0.78
	c.UI.Font = "System"
	c.UI.FontSize = 13
	c.Sidebar.Width = 266
	c.Terminal.Font = "JetBrains Mono"
	c.Terminal.FontSize = 14
	c.Terminal.LineHeight = 1.25
	c.Terminal.FontWeight = 400
	c.PaneGap = 8
	c.Voice.Enabled = false
	c.Voice.Language = "zh-CN"
	c.Voice.Mode = "hold"
	return c
}

type karasVersionRow struct {
	Text string `json:"text"`
	At   int64  `json:"at"`
}

type (
	karasSetWKey   struct{}
	karasPageInKey struct{}
)

type karasSettingsState struct {
	open         bool
	pres         presence
	page         string // home, theme, keys, voice, remote, config, updates
	pageSeq      int
	pageDir      float32 // +1 forward drill-in, -1 back to home
	loaded       bool
	watchStarted bool
	modTime      time.Time
	cfg          karasQuickConfig
	rawText      string
	lastEdit     string
	lastVibKey   string
	ed           editor.State
	errMsg       string
	status       string
	// Version history drawer & read-only preview
	versionsOpen bool
	versions     []karasVersionRow
	previewIdx   int // -1 when not previewing
	previewEd    editor.State
}

func (st *karasSettingsState) goPage(next string, dir float32) {
	if st.page == next {
		return
	}
	st.page = next
	st.pageSeq++
	st.pageDir = dir
}
var (
	karasSetMu     sync.Mutex
	karasSetStates = map[*App]*karasSettingsState{}
)

func (a *App) karasSettings() *karasSettingsState {
	karasSetMu.Lock()
	defer karasSetMu.Unlock()
	st := karasSetStates[a]
	if st == nil {
		st = &karasSettingsState{
			page:       "home",
			cfg:        karasDefaultConfig(),
			previewIdx: -1,
		}
		karasSetStates[a] = st
	}
	return st
}

// KarasOpenSettings opens Karas's original native Settings modal on page ("home", "config", "theme", etc.).
func (a *App) KarasOpenSettings(page string) {
	st := a.karasSettings()
	st.ensureLoaded(a)
	if page == "" {
		page = "home"
	}
	st.page = page
	st.pageDir = 0
	st.open = true
	st.versionsOpen = false
	st.previewIdx = -1
	if page == "config" {
		st.syncEditorFromDisk()
	}
	if a.win != nil {
		a.win.Invalidate()
	}
}

func (st *karasSettingsState) settingsPath() string {
	return filepath.Join(karasConfigDir(), "settings.jsonc")
}

func (st *karasSettingsState) historyPath() string {
	return filepath.Join(karasConfigDir(), "settings-history.json")
}

func (st *karasSettingsState) ensureLoaded(a *App) {
	if st.loaded {
		return
	}
	st.loaded = true
	st.cfg = karasDefaultConfig()
	path := st.settingsPath()
	if raw, err := os.ReadFile(path); err == nil && strings.TrimSpace(string(raw)) != "" {
		if fi, err := os.Stat(path); err == nil {
			st.modTime = fi.ModTime()
		}
		st.rawText = string(raw)
		if parsed, issue := karasInspectConfig(st.rawText); issue == "" {
			st.cfg = parsed
		}
	} else {
		b, _ := json.MarshalIndent(st.cfg, "", "  ")
		st.rawText = string(b) + "\n"
	}
	st.lastEdit = st.rawText
	st.ed.Buffer = editor.NewBuffer(st.rawText)
	st.loadVersions()
	st.applyLive(a)
	st.startDiskWatcher(a)
}

// startDiskWatcher watches ~/.config/karas/settings.jsonc for external/AI edits
// and hot-reloads theme, vibrancy/glass, fonts, and layout immediately on disk change.
func (st *karasSettingsState) startDiskWatcher(a *App) {
	if st.watchStarted || a == nil {
		return
	}
	st.watchStarted = true
	path := st.settingsPath()
	go func() {
		tk := time.NewTicker(500 * time.Millisecond)
		defer tk.Stop()
		for {
			select {
			case <-a.ctxOrBg().Done():
				return
			case <-tk.C:
				fi, err := os.Stat(path)
				if err != nil {
					continue
				}
				mt := fi.ModTime()
				if !mt.After(st.modTime) {
					continue
				}
				raw, err := os.ReadFile(path)
				if err != nil || strings.TrimSpace(string(raw)) == "" {
					continue
				}
				text := string(raw)
				parsed, issue := karasInspectConfig(text)
				if issue != "" {
					continue
				}
				a.update(func() {
					st.reloadExternal(a, text, parsed, mt)
				})
			}
		}
	}()
}

func (st *karasSettingsState) reloadExternal(a *App, text string, parsed karasQuickConfig, mt time.Time) {
	st.modTime = mt
	if text == st.rawText {
		return
	}
	if st.rawText != "" {
		st.recordVersion(st.rawText)
	}
	st.cfg = parsed
	st.rawText = text
	st.lastEdit = text
	if !(st.open && st.page == "config") {
		st.ed.Buffer = editor.NewBuffer(text)
	}
	st.errMsg = ""
	st.applyLive(a)
}

func (st *karasSettingsState) syncEditorFromDisk() {
	if raw, err := os.ReadFile(st.settingsPath()); err == nil && strings.TrimSpace(string(raw)) != "" {
		st.rawText = string(raw)
	}
	st.lastEdit = st.rawText
	st.ed.Buffer = editor.NewBuffer(st.rawText)
	st.errMsg = ""
	st.status = ""
	st.loadVersions()
}

func (st *karasSettingsState) loadVersions() {
	raw, err := os.ReadFile(st.historyPath())
	if err != nil {
		return
	}
	var rows []karasVersionRow
	if json.Unmarshal(raw, &rows) == nil {
		st.versions = rows
	}
}

func (st *karasSettingsState) recordVersion(text string) {
	if len(st.versions) > 0 && st.versions[0].Text == text {
		return
	}
	next := []karasVersionRow{{Text: text, At: time.Now().UnixMilli()}}
	for _, r := range st.versions {
		if r.Text != text && len(next) < 20 {
			next = append(next, r)
		}
	}
	st.versions = next
	if dir := karasConfigDir(); os.MkdirAll(dir, 0o700) == nil {
		if b, err := json.MarshalIndent(next, "", "  "); err == nil {
			_ = os.WriteFile(st.historyPath(), b, 0o600)
		}
	}
}

func (st *karasSettingsState) persistConfig(a *App, text string) {
	dir := karasConfigDir()
	_ = os.MkdirAll(dir, 0o700)
	if st.rawText != "" && st.rawText != text {
		st.recordVersion(st.rawText)
	}
	tmp := st.settingsPath() + ".tmp"
	if err := os.WriteFile(tmp, []byte(text), 0o600); err == nil {
		_ = os.Rename(tmp, st.settingsPath())
		if fi, err := os.Stat(st.settingsPath()); err == nil {
			st.modTime = fi.ModTime()
		}
	}
	st.rawText = text
	st.lastEdit = text
	st.applyLive(a)
}

func (st *karasSettingsState) persistStruct(a *App) {
	b, _ := json.MarshalIndent(st.cfg, "", "  ")
	text := string(b) + "\n"
	st.ed.Buffer = editor.NewBuffer(text)
	st.persistConfig(a, text)
}

func (st *karasSettingsState) applyLive(a *App) {
	switch st.cfg.Appearance {
	case "light":
		a.themeSetting = "light"
	case "system":
		a.themeSetting = "system"
	default:
		a.themeSetting = "dark"
		for _, pr := range karasThemePresets {
			if pr.ID == st.cfg.Theme && pr.AlmaTheme != "" {
				a.themeSetting = pr.AlmaTheme
				break
			}
		}
	}
	if st.cfg.Sidebar.Width >= 160 && st.cfg.Sidebar.Width <= 480 {
		a.sidebarWidth = float32(st.cfg.Sidebar.Width)
		a.sb.width = float32(st.cfg.Sidebar.Width)
	}
	// Clear any per-screen temporary font size override so Settings terminal.fontSize applies immediately.
	if a.hdt().size > 0 && a.hdt().size != float32(st.cfg.Terminal.FontSize) {
		a.hdt().size = 0
	}
	st.lastVibKey = ""
	a.karasSyncVibrancy()
	a.hdtRedraw()
}

func karasStripJSONC(src string) string {
	var out strings.Builder
	inStr := false
	esc := false
	for i := 0; i < len(src); i++ {
		c := src[i]
		if inStr {
			out.WriteByte(c)
			if esc {
				esc = false
			} else if c == '\\' {
				esc = true
			} else if c == '"' {
				inStr = false
			}
			continue
		}
		if c == '"' {
			inStr = true
			out.WriteByte(c)
			continue
		}
		if c == '/' && i+1 < len(src) && src[i+1] == '/' {
			for i < len(src) && src[i] != '\n' {
				i++
			}
			if i < len(src) {
				out.WriteByte('\n')
			}
			continue
		}
		if c == '/' && i+1 < len(src) && src[i+1] == '*' {
			i += 2
			for i+1 < len(src) && !(src[i] == '*' && src[i+1] == '/') {
				i++
			}
			i++
			continue
		}
		out.WriteByte(c)
	}
	// Remove trailing commas before } or ] outside strings.
	s := out.String()
	var clean strings.Builder
	inStr, esc = false, false
	for i := 0; i < len(s); i++ {
		c := s[i]
		if inStr {
			clean.WriteByte(c)
			if esc {
				esc = false
			} else if c == '\\' {
				esc = true
			} else if c == '"' {
				inStr = false
			}
			continue
		}
		if c == '"' {
			inStr = true
			clean.WriteByte(c)
			continue
		}
		if c == ',' {
			j := i + 1
			for j < len(s) && (s[j] == ' ' || s[j] == '\t' || s[j] == '\r' || s[j] == '\n') {
				j++
			}
			if j < len(s) && (s[j] == '}' || s[j] == ']') {
				continue
			}
		}
		clean.WriteByte(c)
	}
	return clean.String()
}

func karasInspectConfig(text string) (karasQuickConfig, string) {
	def := karasDefaultConfig()
	stripped := karasStripJSONC(text)
	var raw map[string]any
	if err := json.Unmarshal([]byte(stripped), &raw); err != nil {
		return def, karasTr("Invalid JSONC: ", "JSONC 语法错误：") + err.Error()
	}
	allowedTop := map[string]bool{
		"appearance": true, "theme": true, "window": true, "ui": true,
		"sidebar": true, "terminal": true, "paneGap": true, "voice": true,
	}
	for k := range raw {
		if !allowedTop[k] {
			return def, karasTr("Unknown setting: ", "不支持的配置项：") + k
		}
	}
	parsed, err := karasParseRawConfig(stripped, def)
	if err != nil {
		return def, err.Error()
	}
	def = parsed
	if !slices.Contains([]string{"system", "light", "dark"}, def.Appearance) {
		return def, karasTr("appearance expects system / light / dark", "appearance 应为 system / light / dark")
	}
	validThemes := []string{"herdr", "catppuccin-mocha", "graphite", "ink", "moss", "atom-one-dark", "paper"}
	if !slices.Contains(validThemes, def.Theme) {
		return def, karasTr("Unknown theme: ", "不支持的主题：") + def.Theme
	}
	validMats := []string{"none", "sidebar", "frosted", "glass", "glass-clear"}
	if !slices.Contains(validMats, def.Window.Material) {
		return def, karasTr("window.material expects none / sidebar / frosted / glass / glass-clear", "window.material 应为 none / sidebar / frosted / glass / glass-clear")
	}
	if def.Window.Opacity < 0.35 || def.Window.Opacity > 1.0 {
		return def, karasTr("window.opacity expects 0.35–1.0", "window.opacity 应为 0.35–1.0")
	}
	if def.UI.FontSize < 10 || def.UI.FontSize > 22 {
		return def, karasTr("ui.fontSize expects 10–22", "ui.fontSize 应为 10–22")
	}
	if def.Sidebar.Width < 160 || def.Sidebar.Width > 480 {
		return def, karasTr("sidebar.width expects 160–480", "sidebar.width 应为 160–480")
	}
	if def.Terminal.FontSize < 8 || def.Terminal.FontSize > 32 {
		return def, karasTr("terminal.fontSize expects 8–32", "terminal.fontSize 应为 8–32")
	}
	if def.Terminal.LineHeight < 0.8 || def.Terminal.LineHeight > 2.0 {
		return def, karasTr("terminal.lineHeight expects 0.8–2.0", "terminal.lineHeight 应为 0.8–2.0")
	}
	if def.Terminal.FontWeight < 200 || def.Terminal.FontWeight > 700 {
		return def, karasTr("terminal.fontWeight expects 200–700", "terminal.fontWeight 应为 200–700")
	}
	if !slices.Contains([]int{0, 4, 8, 12}, def.PaneGap) {
		return def, karasTr("paneGap expects 0 / 4 / 8 / 12", "paneGap 应为 0 / 4 / 8 / 12")
	}
	if !slices.Contains([]string{"hold", "toggle"}, def.Voice.Mode) {
		return def, karasTr("voice.mode expects hold / toggle", "voice.mode 应为 hold / toggle")
	}
	return def, ""
}

// karasSettingsOverlay draws Karas's original native Settings modal dialog
// over the main window with smooth spring physics.
func (a *App) karasSettingsOverlay(c *ui.Context, p *theme.Palette) {
	st := a.karasSettings()
	if !st.pres.shown(st.open) {
		return
	}
	st.ensureLoaded(a)

	targetW := float32(494)
	if st.page == "config" {
		targetW = 660
	}

	backdrop := ui.Box(c.Key("karas-settings-overlay")).
		Absolute().Top(0).Right(0).Bottom(0).Left(0).
		Justify(ui.Center).AlignItems(ui.Center)
	bgOp := st.pres.progress(backdrop, st.open, dialogDuration, cssEaseOut)
	backdrop.Background(ui.RGBA(0, 0, 0, 0.50*bgOp))
	if !st.open {
		backdrop.IgnoreInput(true)
	}

	backdrop.Children(func() {
		// Click outside the modal card dismisses with the exit spring.
		dismiss := ui.ButtonBase(c.Key("karas-settings-dismiss")).
			Absolute().Top(0).Right(0).Bottom(0).Left(0).Label(karasTr("Close", "关闭"))
		if dismiss.Clicked() && st.open {
			st.open = false
		}

		ui.Box(c.Key("karas-settings-stage")).
			Absolute().Top(0).Right(0).Bottom(0).Left(0).
			Justify(ui.Center).AlignItems(ui.Center).
			PassThrough().
			Children(func() {
				modal := ui.Column(c.Key("karas-settings-card")).
					MaxWidthPercent(94).
					MaxHeightPercent(88).
					Radius(14).
					Background(p.Popover).
					Border(1, p.Border).
					Shadow(0, 14, 42, 0, p.CardShadow).
					Clip()
				if st.pres.entering {
					modal.Jump(karasSetWKey{}, targetW)
				}
				curW := modal.Spring(karasSetWKey{}, targetW, hdsSpring.Spring)
				modal.Width(curW)
				st.pres.dialogPanel(modal, st.open)
				modal.Children(func() {
			// Modal top header with Back (on sub-pages) + Title + Close button
			ui.Row(c.Key("hdr")).FillWidth().Height(46).Shrink(0).Padding(0, 12, 0, 14).Gap(8).
				AlignItems(ui.Center).BorderWidth(0, 0, 1, 0).BorderColor(p.Border.Alpha(.6)).
				Children(func() {
					if st.page != "home" {
						bb := a.hdsIconButton(c, p, "back", luChevronLeft, karasTr("Back", "返回"), false, false, false)
						if bb.Clicked() {
							st.goPage("home", -1)
							st.versionsOpen = false
							st.previewIdx = -1
						}
					}
					ui.Text(c.Key("ttl"), karasSettingsPageTitle(st.page)).
						Grow(1).FontSize(14).FontWeight(600).TextColor(p.Foreground)
					if a.hdsIconButton(c, p, "close", hdciX, karasTr("Close", "关闭"), false, false, false).Clicked() {
						st.open = false
					}
				})

			// Page content with horizontal slide + opacity entrance on drill-in/back
			ui.Scroll(c.Key("body")).Grow(1).FillWidth().MinHeight(0).Children(func() {
				pageBox := ui.Column(c.Key(fmt.Sprintf("page-%s-%d", st.page, st.pageSeq))).
					FillWidth().Padding(14, 16, 16, 16).Gap(12)
				if st.pageDir != 0 {
					first := ui.Local(pageBox, karasPageInKey{}, func() bool { return true })
					if *first {
						*first = false
						pageBox.Jump(karasPageInKey{}, 0)
					}
					v := pageBox.AnimateWith(karasPageInKey{}, 1, 220*time.Millisecond, hdsEaseOut)
					if v < 1 {
						pageBox.Opacity(v).Translate(st.pageDir*20*(1-v), 0)
					}
				}
				pageBox.Children(func() {
					switch st.page {
					case "theme":
						a.karasSettingsThemePage(c, p, st)
					case "keys":
						a.karasSettingsKeysPage(c, p)
					case "voice":
						a.karasSettingsVoicePage(c, p, st)
					case "remote":
						a.karasSettingsRemotePage(c, p)
					case "config":
						a.karasSettingsConfigPage(c, p, st)
					case "updates":
						a.karasSettingsAboutPage(c, p)
					default:
						a.karasSettingsHomePage(c, p, st)
					}
				})
			})
		})
			})
	})
}

func karasSettingsPageTitle(page string) string {
	switch page {
	case "theme":
		return karasTr("Theme", "主题")
	case "keys":
		return karasTr("Keyboard shortcuts", "快捷键")
	case "voice":
		return karasTr("Dictation", "语音听写")
	case "remote":
		return karasTr("Remote & Mobile", "远程与移动端")
	case "config":
		return "settings.jsonc"
	case "updates":
		return karasTr("About Karas", "关于 Karas")
	default:
		return karasTr("Settings", "设置")
	}
}

func karasSettingsGroup(c *ui.Context, p *theme.Palette, key string, fn func()) {
	ui.Column(c.Key(key)).FillWidth().Radius(10).Background(p.Card).Border(1, p.Border.Alpha(.65)).Clip().Children(fn)
}

func karasRowSep(c *ui.Context, p *theme.Palette) {
	ui.Box(c).FillWidth().Height(1).Background(p.Border.Alpha(.45))
}

func (a *App) karasSettingsHomePage(c *ui.Context, p *theme.Palette, st *karasSettingsState) {
	// Group 1: Appearance, Theme, Language
	karasSettingsGroup(c, p, "g1", func() {
		// Appearance segmented control
		ui.Row(c.Key("app-row")).FillWidth().MinHeight(42).Padding(8, 12).Gap(10).AlignItems(ui.Center).Children(func() {
			ui.Text(c.Key("l"), karasTr("Appearance", "外观")).Grow(1).FontSize(13).TextColor(p.Foreground)
			karasSeg(c.Key("seg"), p, [][2]string{
				{"system", karasTr("System", "跟随系统")},
				{"light", karasTr("Light", "浅色")},
				{"dark", karasTr("Dark", "深色")},
			}, st.cfg.Appearance, func(v string) {
				st.cfg.Appearance = v
				st.persistStruct(a)
			})
		})
		karasRowSep(c.Key("s1"), p)

		// Theme drill-in row with 5-color swatch strip
		curPreset := karasThemePresetFor(st.cfg.Theme, st.cfg.Appearance == "light")
		if karasNavRow(c.Key("theme-row"), p, karasTr("Theme", "主题"), func() {
			ui.Row(c).Gap(6).AlignItems(ui.Center).Children(func() {
				karasSwatchStrip(c.Key("sw"), p, curPreset)
				ui.Text(c.Key("nm"), curPreset.Name).FontSize(12.5).TextColor(p.MutedForeground)
			})
		}) {
			st.goPage("theme", 1)
		}
		karasRowSep(c.Key("s2"), p)
		// Language segmented control
		curLang := "en"
		if strings.HasPrefix(strings.ToLower(i18n.Language()), "zh") {
			curLang = "zh-CN"
		}
		ui.Row(c.Key("lang-row")).FillWidth().MinHeight(42).Padding(8, 12).Gap(10).AlignItems(ui.Center).Children(func() {
			ui.Text(c.Key("l"), karasTr("Language", "语言")).Grow(1).FontSize(13).TextColor(p.Foreground)
			karasSeg(c.Key("lseg"), p, [][2]string{
				{"zh-CN", "简体中文"},
				{"en", "English"},
			}, curLang, func(v string) {
				i18n.SetLanguage(v)
				if a.client != nil {
					go func() { _ = a.client.UpdateSettings(a.ctx, map[string]any{"general": map[string]any{"language": v}}) }()
				}
			})
		})
	})

	// Group 2: Remote & Mobile, Dictation, Keyboard shortcuts
	karasSettingsGroup(c, p, "g2", func() {
		if karasNavRow(c.Key("rem-row"), p, karasTr("Remote & Mobile", "远程与移动端"), func() {
			ui.Text(c, karasTr("This computer", "本机")).FontSize(12.5).TextColor(p.MutedForeground)
		}) {
			st.goPage("remote", 1)
		}
		karasRowSep(c.Key("s3"), p)

		voiceDetail := karasTr("Off", "已关闭")
		if st.cfg.Voice.Enabled {
			if st.cfg.Voice.Mode == "hold" {
				voiceDetail = karasTr("Hold to talk", "按住说话")
			} else {
				voiceDetail = karasTr("Tap to talk", "点击切换")
			}
		}
		if karasNavRow(c.Key("voice-row"), p, karasTr("Dictation", "语音听写"), func() {
			ui.Text(c, voiceDetail).FontSize(12.5).TextColor(p.MutedForeground)
		}) {
			st.goPage("voice", 1)
		}
		karasRowSep(c.Key("s4"), p)

		if karasNavRow(c.Key("keys-row"), p, karasTr("Keyboard shortcuts", "快捷键"), func() {
			karasKbd(c, p, "⌘/")
		}) {
			st.goPage("keys", 1)
		}
	})

	// Group 3: Edit settings.jsonc
	karasSettingsGroup(c, p, "g3", func() {
		b := ui.ButtonBase(c.Key("cfg-row")).FillWidth().Padding(10, 12).Gap(8).AlignItems(ui.Center).
			Label("settings.jsonc")
		if b.Hovered() {
			b.Background(p.Muted.Alpha(.5))
		}
		b.Transition(colorFade(hoverDuration))
		mgPress(b, .985, b.Pressed())
		b.Children(func() {
			ui.Column(c.Key("col")).Grow(1).Gap(2).AlignItems(ui.Start).Children(func() {
				ui.Text(c.Key("t"), karasTr("Edit configuration", "编辑配置文件")).FontSize(13).FontWeight(500).TextColor(p.Foreground)
				ui.Text(c.Key("p"), "~/.config/karas/settings.jsonc").Font(a.uiCodeFont()).FontSize(11.5).TextColor(p.MutedForeground)
			})
			karasKbd(c.Key("k"), p, "⇧⌘,")
			ui.Icon(c.Key("ch"), hdcs2ChevronRight).Size(12, 12).TextColor(p.MutedForeground)
		})
		if b.Clicked() {
			st.syncEditorFromDisk()
			st.goPage("config", 1)
		}
	})

	// Footer: Karas · Native + About >
	ui.Row(c.Key("foot")).FillWidth().Padding(4, 4, 0, 4).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
		ui.Text(c, "Karas · Native").FontSize(11.5).TextColor(p.MutedForeground)
		ab := ui.ButtonBase(c.Key("about")).Gap(4).Padding(3, 6).Radius(5).AlignItems(ui.Center).Label(karasTr("About", "关于"))
		if ab.Hovered() {
			ab.Background(p.Muted.Alpha(.5))
		}
		ab.Transition(colorFade(hoverDuration))
		mgPress(ab, .96, ab.Pressed())
		ab.Children(func() {
			ui.Text(c, karasTr("About", "关于")).FontSize(12).TextColor(p.MutedForeground)
			ui.Icon(c, hdcs2ChevronRight).Size(11, 11).TextColor(p.MutedForeground)
		})
		if ab.Clicked() {
			st.goPage("updates", 1)
		}
	})
}
func karasThemePresetFor(id string, light bool) karasThemePreset {
	if light {
		return karasThemePresets[len(karasThemePresets)-1]
	}
	for _, pr := range karasThemePresets {
		if pr.ID == id {
			return pr
		}
	}
	return karasThemePresets[0]
}

func karasSwatchStrip(c *ui.Context, p *theme.Palette, pr karasThemePreset) {
	ui.Row(c).Padding(3, 4).Gap(2.5).Radius(5).Background(ui.Hex(pr.Background)).Border(1, p.Border.Alpha(.7)).AlignItems(ui.Center).Children(func() {
		for i, hex := range pr.Swatches {
			ui.Box(c.Key(fmt.Sprintf("s%d", i))).Size(6, 10).Radius(2).Background(ui.Hex(hex))
		}
	})
}

func (a *App) karasSettingsThemePage(c *ui.Context, p *theme.Palette, st *karasSettingsState) {
	active := karasThemePresetFor(st.cfg.Theme, st.cfg.Appearance == "light").ID
	karasSettingsGroup(c, p, "themes", func() {
		for i, pr := range karasThemePresets {
			preset := pr
			if i > 0 {
				karasRowSep(c.Key(fmt.Sprintf("sep-%d", i)), p)
			}
			sel := preset.ID == active
			b := ui.ButtonBase(c.Key("th-"+preset.ID)).FillWidth().MinHeight(42).Padding(8, 12).Gap(10).AlignItems(ui.Center).Label(preset.Name)
			if b.Hovered() {
				b.Background(p.Muted.Alpha(.5))
			}
			b.Transition(colorFade(hoverDuration))
			mgPress(b, .985, b.Pressed())
			b.Children(func() {
				karasSwatchStrip(c.Key("sw"), p, preset)
				ui.Text(c.Key("nm"), preset.Name).Grow(1).FontSize(13).FontWeight(500).TextColor(p.Foreground).TextAlign(ui.Start)
				modeLbl := karasTr("Dark", "深色")
				if preset.Light {
					modeLbl = karasTr("Light", "浅色")
				}
				ui.Text(c.Key("m"), modeLbl).FontSize(11.5).TextColor(p.MutedForeground)
				if sel {
					ui.Icon(c.Key("ck"), luCheck).Size(14, 14).TextColor(p.Foreground)
				} else {
					ui.Box(c.Key("sp")).Size(14, 14)
				}
			})
			if b.Clicked() {
				st.cfg.Theme = preset.ID
				if preset.Light {
					st.cfg.Appearance = "light"
				} else {
					st.cfg.Appearance = "dark"
				}
				st.persistStruct(a)
			}
		}
	})
}

func (a *App) karasSettingsKeysPage(c *ui.Context, p *theme.Palette) {
	rows := [][2]string{
		{karasTr("Settings", "设置"), "⌘,"},
		{karasTr("Edit configuration", "编辑配置文件"), "⇧⌘,"},
		{karasTr("Search", "搜索"), "⌘K"},
		{karasTr("Toggle sidebar", "切换侧栏"), "⌘B"},
		{karasTr("New session", "新建会话"), "⌘N"},
		{karasTr("Files", "文件"), "⌘P"},
		{karasTr("Back", "后退"), "⌘["},
		{karasTr("Forward", "前进"), "⌘]"},
		{karasTr("Find in conversation", "在会话中查找"), "⌘F"},
		{karasTr("Keyboard shortcuts", "快捷键"), "⌘/"},
	}
	karasSettingsGroup(c, p, "keys", func() {
		for i, r := range rows {
			if i > 0 {
				karasRowSep(c.Key(fmt.Sprintf("s-%d", i)), p)
			}
			ui.Row(c.Key(fmt.Sprintf("k-%d", i))).FillWidth().MinHeight(38).Padding(6, 12).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
				ui.Text(c, r[0]).FontSize(13).TextColor(p.Foreground)
				karasKbd(c.Key("kbd"), p, r[1])
			})
		}
	})
}

func (a *App) karasSettingsVoicePage(c *ui.Context, p *theme.Palette, st *karasSettingsState) {
	karasSettingsGroup(c, p, "voice", func() {
		ui.Row(c.Key("en")).FillWidth().MinHeight(42).Padding(8, 12).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
			ui.Text(c, karasTr("Enable voice dictation", "启用语音听写")).FontSize(13).TextColor(p.Foreground)
			if ui.Checkbox(c.Key("cb"), &st.cfg.Voice.Enabled, "").Changed() {
				st.persistStruct(a)
			}
		})
		karasRowSep(c.Key("s1"), p)
		ui.Row(c.Key("mode")).FillWidth().MinHeight(42).Padding(8, 12).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
			ui.Text(c, karasTr("Trigger mode", "触发方式")).FontSize(13).TextColor(p.Foreground)
			karasSeg(c.Key("mseg"), p, [][2]string{
				{"hold", karasTr("Hold to talk", "按住说话")},
				{"toggle", karasTr("Tap to talk", "点击切换")},
			}, st.cfg.Voice.Mode, func(v string) {
				st.cfg.Voice.Mode = v
				st.persistStruct(a)
			})
		})
		karasRowSep(c.Key("s2"), p)
		ui.Row(c.Key("lang")).FillWidth().MinHeight(42).Padding(8, 12).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
			ui.Text(c, karasTr("Recognition language", "识别语言")).FontSize(13).TextColor(p.Foreground)
			karasSeg(c.Key("lseg"), p, [][2]string{
				{"zh-CN", "中文"},
				{"en-US", "English"},
			}, st.cfg.Voice.Language, func(v string) {
				st.cfg.Voice.Language = v
				st.persistStruct(a)
			})
		})
	})
}

func (a *App) karasSettingsRemotePage(c *ui.Context, p *theme.Palette) {
	host, _ := os.Hostname()
	karasSettingsGroup(c, p, "remote", func() {
		ui.Row(c.Key("h")).FillWidth().MinHeight(42).Padding(8, 12).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
			ui.Text(c, karasTr("This computer", "本机名称")).FontSize(13).TextColor(p.Foreground)
			ui.Text(c, host).FontSize(12.5).TextColor(p.MutedForeground)
		})
		karasRowSep(c.Key("s1"), p)
		ui.Row(c.Key("eng")).FillWidth().MinHeight(42).Padding(8, 12).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
			ui.Text(c, karasTr("Runtime", "运行后端")).FontSize(13).TextColor(p.Foreground)
			ui.Text(c, "Herdr Core · Native Go").FontSize(12.5).TextColor(p.MutedForeground)
		})
	})
}

func (a *App) karasSettingsConfigPage(c *ui.Context, p *theme.Palette, st *karasSettingsState) {
	if st.ed.Buffer == nil {
		st.ed.Buffer = editor.NewBuffer(st.rawText)
	}

	// Toolbar: path + Version history + Format + Restore defaults
	ui.Row(c.Key("cbar")).FillWidth().Gap(6).AlignItems(ui.Center).Children(func() {
		ui.Text(c.Key("path"), "~/.config/karas/settings.jsonc").Grow(1).Font(a.uiCodeFont()).FontSize(11.5).TextColor(p.MutedForeground).MaxLines(1)
		if karasPillBtn(c.Key("hist"), p, karasTr("History", "版本历史"), st.versionsOpen) {
			st.versionsOpen = !st.versionsOpen
			if st.versionsOpen {
				st.loadVersions()
			}
		}
		if karasPillBtn(c.Key("fmt"), p, karasTr("Format", "格式化"), false) {
			cur := st.ed.Buffer.String()
			if parsed, issue := karasInspectConfig(cur); issue == "" {
				b, _ := json.MarshalIndent(parsed, "", "  ")
				formatted := string(b) + "\n"
				st.ed.Buffer = editor.NewBuffer(formatted)
				st.cfg = parsed
				st.persistConfig(a, formatted)
				st.status = karasTr("Formatted & saved", "已格式化并保存")
			}
		}
		if karasPillBtn(c.Key("rst"), p, karasTr("Defaults", "恢复默认"), false) {
			st.cfg = karasDefaultConfig()
			st.persistStruct(a)
			st.status = karasTr("Restored defaults", "已恢复默认配置")
		}
	})

	// Smooth spring-expanding Version History drawer
	hdsReveal(c, "karas-ver-drawer", st.versionsOpen, func(ui.Element) {
		karasSettingsGroup(c, p, "ver-list", func() {
			if len(st.versions) == 0 {
				ui.Text(c.Key("empty"), karasTr("Previous versions appear here after edits.", "修改配置后，此处会保留历史版本。")).
					Padding(10, 12).FontSize(12).TextColor(p.MutedForeground)
				return
			}
			for i, vr := range st.versions {
				if i >= 8 {
					break
				}
				idx := i
				if i > 0 {
					karasRowSep(c.Key(fmt.Sprintf("vs-%d", i)), p)
				}
				ts := time.UnixMilli(vr.At).Format("01-02 15:04:05")
				b := ui.ButtonBase(c.Key(fmt.Sprintf("v-%d", i))).FillWidth().Padding(7, 12).Gap(8).AlignItems(ui.Center).Label(ts)
				if b.Hovered() || st.previewIdx == idx {
					b.Background(p.Muted.Alpha(.5))
				}
				b.Transition(colorFade(hoverDuration))
				b.Children(func() {
					ui.Text(c, ts).Font(a.uiCodeFont()).FontSize(12).TextColor(p.Foreground)
					ui.Box(c).Grow(1)
					ui.Text(c, karasTr("Preview", "预览")).FontSize(11.5).TextColor(p.MutedForeground)
				})
				if b.Clicked() {
					st.previewIdx = idx
					st.previewEd.Buffer = editor.NewBuffer(vr.Text)
					st.previewEd.ReadOnly = true
					st.versionsOpen = false
				}
			}
		})
	})

	// Read-only version preview mode
	if st.previewIdx >= 0 && st.previewIdx < len(st.versions) {
		row := st.versions[st.previewIdx]
		st.previewEd.Theme = editor.DefaultTheme(p.UI())
		st.previewEd.Font = ui.Font{Family: a.uiCodeFont(), Size: 12.5}
		ui.Box(c.Key("prev-box")).FillWidth().Height(260).Radius(8).Border(1, p.Border).Clip().Children(func() {
			editor.View(c.Key("ped"), &st.previewEd).FillWidth().FillHeight()
		})
		ui.Row(c.Key("prev-acts")).FillWidth().Gap(8).AlignItems(ui.Center).Children(func() {
			ui.Text(c, karasTr("Preview · ", "预览 · ")+time.UnixMilli(row.At).Format("01-02 15:04:05")).
				Grow(1).FontSize(12).TextColor(p.MutedForeground)
			if karasPillBtn(c.Key("pcancel"), p, karasTr("Cancel", "取消"), false) {
				st.previewIdx = -1
			}
			rb := ui.ButtonBase(c.Key("prestore")).Padding(5, 12).Radius(radiusMd).Background(p.Primary).Label(karasTr("Restore", "恢复此版本"))
			rb.Children(func() { ui.Text(c, karasTr("Restore", "恢复此版本")).FontSize(12).FontWeight(500).TextColor(p.PrimaryForeground) })
			if rb.Clicked() {
				if parsed, issue := karasInspectConfig(row.Text); issue == "" {
					st.cfg = parsed
					st.ed.Buffer = editor.NewBuffer(row.Text)
					st.persistConfig(a, row.Text)
					st.previewIdx = -1
					st.status = karasTr("Restored version", "已恢复该版本")
				}
			}
		})
		return
	}

	// Live editable native code editor for settings.jsonc
	st.ed.Theme = editor.DefaultTheme(p.UI())
	st.ed.Font = ui.Font{Family: a.uiCodeFont(), Size: 12.5}
	st.ed.ReadOnly = false
	ui.Box(c.Key("ed-box")).FillWidth().Height(300).Radius(8).Border(1, p.Border).Clip().Children(func() {
		editor.View(c.Key("ed"), &st.ed).FillWidth().FillHeight()
	})

	// Live validation & auto-save when edited text is valid JSONC
	curText := st.ed.Buffer.String()
	if curText != st.lastEdit {
		st.lastEdit = curText
		if parsed, issue := karasInspectConfig(curText); issue != "" {
			st.errMsg = issue
			st.status = ""
		} else {
			st.errMsg = ""
			st.cfg = parsed
			st.persistConfig(a, curText)
			st.status = karasTr("Saved automatically", "已自动保存")
		}
	}

	ui.Row(c.Key("status")).FillWidth().AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
		switch {
		case st.errMsg != "":
			ui.Text(c.Key("err"), st.errMsg).FontSize(12).TextColor(p.Destructive).Wrap()
		case st.status != "":
			ui.Text(c.Key("ok"), st.status).FontSize(12).TextColor(msgGreen(p))
		default:
			ui.Text(c.Key("hint"), karasTr("Valid edits save automatically.", "有效的更改会自动保存。")).FontSize(12).TextColor(p.MutedForeground)
		}
		done := ui.ButtonBase(c.Key("done")).Padding(5, 14).Radius(radiusMd).Background(p.Primary).Label(karasTr("Done", "完成"))
		mgPress(done, .96, done.Pressed())
		done.Children(func() { ui.Text(c, karasTr("Done", "完成")).FontSize(12.5).FontWeight(500).TextColor(p.PrimaryForeground) })
		if done.Clicked() {
			st.goPage("home", -1)
		}
	})
}
func (a *App) karasSettingsAboutPage(c *ui.Context, p *theme.Palette) {
	host, _ := os.Hostname()
	karasSettingsGroup(c, p, "about", func() {
		ui.Row(c.Key("v")).FillWidth().MinHeight(40).Padding(8, 12).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
			ui.Text(c, "Karas · Native Metal").FontSize(13).FontWeight(500).TextColor(p.Foreground)
			ui.Text(c, "0.2.0 ("+runtime.GOOS+"/"+runtime.GOARCH+")").FontSize(12).TextColor(p.MutedForeground)
		})
		karasRowSep(c.Key("s1"), p)
		ui.Row(c.Key("d")).FillWidth().MinHeight(40).Padding(8, 12).AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
			ui.Text(c, karasTr("Device", "设备")).FontSize(13).TextColor(p.Foreground)
			ui.Text(c, host).FontSize(12).TextColor(p.MutedForeground)
		})
	})
	karasSettingsGroup(c, p, "lic", func() {
		ui.Column(c.Key("in")).FillWidth().Padding(10, 12).Gap(4).Children(func() {
			ui.Text(c.Key("t"), karasTr("Open Source Licenses", "开源许可")).FontSize(12.5).FontWeight(500).TextColor(p.Foreground)
			ui.Text(c.Key("b"), "MyGo UI (MIT) · JetBrains Mono Nerd Font (OFL 1.1) · Lucide Icons (ISC) · ncruces/go-sqlite3 (MIT)").
				FontSize(11.5).LineHeight(1.5).TextColor(p.MutedForeground).Wrap()
		})
	})
}

func karasNavRow(c *ui.Context, p *theme.Palette, label string, detail func()) bool {
	b := ui.ButtonBase(c).FillWidth().MinHeight(42).Padding(8, 12).Gap(8).AlignItems(ui.Center).Label(label)
	if b.Hovered() {
		b.Background(p.Muted.Alpha(.5))
	}
	b.Transition(colorFade(hoverDuration))
	mgPress(b, .985, b.Pressed())
	b.Children(func() {
		ui.Text(c.Key("l"), label).Grow(1).FontSize(13).TextColor(p.Foreground).TextAlign(ui.Start)
		if detail != nil {
			detail()
		}
		ui.Icon(c.Key("ch"), hdcs2ChevronRight).Size(12, 12).TextColor(p.MutedForeground)
	})
	return b.Clicked()
}

// karasSeg reuses Alma's spring-sliding thumb segmented control (hdcSegments)
// so Appearance / Language / Voice toggles glide smoothly between options.
func karasSeg(c *ui.Context, p *theme.Palette, items [][2]string, current string, onPick func(string)) {
	labels := make([]string, len(items))
	on := 0
	for i, it := range items {
		labels[i] = it[1]
		if it[0] == current {
			on = i
		}
	}
	if idx := hdcSegments(c, p, "kseg", "", labels, nil, on, false); idx >= 0 && idx < len(items) && idx != on && onPick != nil {
		onPick(items[idx][0])
	}
}

func karasPillBtn(c *ui.Context, p *theme.Palette, label string, active bool) bool {
	b := ui.ButtonBase(c).Padding(4, 9).Radius(6).Label(label)
	fg := p.MutedForeground
	if active {
		b.Background(p.Sel)
		fg = p.Foreground
	} else {
		b.Background(p.Muted)
		if b.Hovered() {
			fg = p.Foreground
		}
	}
	b.Transition(colorFade(hoverDuration))
	fg = fadeColor(b, fgKey{}, fg, hoverDuration)
	mgPress(b, .96, b.Pressed())
	b.Children(func() { ui.Text(c, label).FontSize(12).FontWeight(500).TextColor(fg) })
	return b.Clicked()
}

func karasKbd(c *ui.Context, p *theme.Palette, keys string) {
	ui.Box(c).Padding(2, 6).Radius(5).Background(p.Muted).Border(1, p.Border.Alpha(.7)).Children(func() {
		ui.Text(c, keys).FontSize(11).FontWeight(500).TextColor(p.MutedForeground)
	})
}
