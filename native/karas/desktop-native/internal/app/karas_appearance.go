package app

import (
	"encoding/json"
	"math"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"

	"github.com/yetone/alma/desktop-native/internal/theme"
)

// Karas native appearance engine:
//   - 7 authentic theme palettes (Herdr, Catppuccin Mocha, Graphite, Ink, Moss, Atom One Dark, Paper)
//   - Live macOS Vibrancy / Liquid Glass window material + opacity control (zero restart)
//   - Live UI font / zoom + Terminal & Code font / size / lineHeight / fontWeight

type karasPaletteBundle struct {
	pal   *theme.Palette
	ui    *ui.Theme
	bgHex string
}

var (
	karasPalOnce sync.Once
	karasPals    map[string]karasPaletteBundle
)

func karasInitPalettes() {
	karasPalOnce.Do(func() {
		mkDark := func(bg, card, pop, primary, primaryFg, sec, muted, mutedFg, accent, border, fg, rowFg, sel, codeBg, codeEdge string) karasPaletteBundle {
			p := &theme.Palette{
				Dark:              true,
				Background:        ui.Hex(bg),
				Foreground:        ui.Hex(fg),
				Card:              ui.Hex(card),
				CardForeground:    ui.Hex(fg),
				Popover:           ui.Hex(pop),
				PopoverForeground: ui.Hex(fg),
				Primary:           ui.Hex(primary),
				PrimaryForeground: ui.Hex(primaryFg),
				Secondary:         ui.Hex(sec),
				SecondaryFg:       ui.Hex(rowFg),
				Muted:             ui.Hex(muted),
				MutedForeground:   ui.Hex(mutedFg),
				Accent:            ui.Hex(accent),
				AccentForeground:  ui.Hex(fg),
				Destructive:       ui.Hex("#f28b82"),
				Border:            ui.Hex(border),
				Input:             ui.Hex(border),
				Ring:              ui.Hex(primary),
				Sidebar:           ui.Hex(bg),
				SidebarForeground: ui.Hex(rowFg),
				SidebarAccent:     ui.Hex(card),
				SidebarAccFg:      ui.Hex(fg),
				SidebarBorder:     ui.Hex(border),
				ChatUserBg:        ui.Hex(card),
				ChatUserFg:        ui.Hex(fg),
				Scrollbar:         ui.Hex(mutedFg).Alpha(0.55),
				Sel:               ui.Hex(sel),
				CardEdge:          ui.Hex(border),
				CardShadow:        ui.RGBA(0, 0, 0, 0.55),
				RowFg:             ui.Hex(rowFg),
				CodeBlockBg:       ui.Hex(codeBg),
				CodeBlockEdge:     ui.Hex(codeEdge),
				ComposerBg:        ui.Hex(card),
				Radius:            10,
				FontSize:          13,
			}
			return karasPaletteBundle{pal: p, ui: p.UI(), bgHex: bg}
		}

		// Paper (authentic bright light canvas with indigo-blue accent).
		paper := theme.Light()
		paperCopy := *paper
		paperCopy.Background = ui.Hex("#f5f6f8")
		paperCopy.Sidebar = ui.Hex("#f5f6f8")
		paperCopy.Primary = ui.Hex("#4078f2")
		paperCopy.PrimaryForeground = ui.Hex("#ffffff")
		paperCopy.Ring = ui.Hex("#4078f2")
		paperCopy.Sel = ui.Hex("#e8edf8")

		// Herdr (default dark charcoal with soft cool-blue accent).
		herdrP := *theme.Dark()
		herdrP.Primary = ui.Hex("#6aa6ff")
		herdrP.PrimaryForeground = ui.Hex("#111318")
		herdrP.Ring = ui.Hex("#6aa6ff")

		karasPals = map[string]karasPaletteBundle{
			"herdr": {pal: &herdrP, ui: herdrP.UI(), bgHex: "#1a1a1e"},
			"catppuccin-mocha": mkDark(
				"#1e1e2e", "#26263a", "#2a2a40",
				"#89b4fa", "#11111b",
				"#313244", "#313244", "#9399b2",
				"#3b3d54", "#3c3e56",
				"#cdd6f4", "#bac2de", "#363850",
				"#181825", "#313244",
			),
			"graphite": mkDark(
				"#17191d", "#202329", "#242830",
				"#96b2d7", "#12151a",
				"#2a2e36", "#2a2e36", "#8891a0",
				"#343943", "#313640",
				"#e8ecf2", "#b7c0ce", "#2d323c",
				"#1c1f25", "#2c3039",
			),
			"ink": mkDark(
				"#14161a", "#1c2028", "#202530",
				"#7aa2f7", "#0f1218",
				"#242936", "#242936", "#7f8aa3",
				"#2d3446", "#2b3142",
				"#e6ebf5", "#b2bdd4", "#282e3d",
				"#181b22", "#272d3c",
			),
			"moss": mkDark(
				"#181d1a", "#212824", "#262e29",
				"#8bc48a", "#111713",
				"#2a332d", "#2a332d", "#889a8e",
				"#333e37", "#323d36",
				"#e5eee7", "#b5c5b9", "#2c3630",
				"#1c221e", "#2d3730",
			),
			"atom-one-dark": mkDark(
				"#21252b", "#282c34", "#2c313a",
				"#61afef", "#181b20",
				"#323842", "#323842", "#8b94a5",
				"#3a414d", "#393f4a",
				"#dcdfe4", "#abb2bf", "#333944",
				"#1d2026", "#313640",
			),
			"paper": {pal: &paperCopy, ui: paperCopy.UI(), bgHex: "#ffffff"},
		}
	})
}

func karasPaletteFor(id string, dark bool) karasPaletteBundle {
	karasInitPalettes()
	if !dark {
		return karasPals["paper"]
	}
	if b, ok := karasPals[id]; ok && !b.pal.Dark {
		// User switched Appearance to Dark while Theme was Paper -> use Herdr dark.
		return karasPals["herdr"]
	} else if ok {
		return b
	}
	return karasPals["herdr"]
}

func (a *App) karasPalette(c *ui.Context) *theme.Palette {
	st := a.karasSettings()
	st.ensureLoaded(a)
	dark := c.Theme().Dark
	switch st.cfg.Appearance {
	case "light":
		dark = false
	case "dark":
		dark = true
	}
	b := karasPaletteFor(st.cfg.Theme, dark)
	ui.FlatShadows = !dark
	c.SetTheme(a.uiSTheme(b.ui))
	a.applyMarkdownTheme(b.pal)
	return b.pal
}

// karasVibrancyFor maps settings.jsonc window.material to mygo.Vibrancy.
func karasVibrancyFor(material string) mygo.Vibrancy {
	if runtime.GOOS != "darwin" {
		if runtime.GOOS == "windows" && material != "" && material != "none" {
			return mygo.VibrancyMica
		}
		return mygo.VibrancyNone
	}
	switch strings.ToLower(strings.TrimSpace(material)) {
	case "sidebar":
		return mygo.VibrancySidebar
	case "frosted":
		return mygo.VibrancyUnderWindow
	case "glass":
		return mygo.VibrancyGlass
	case "glass-clear":
		return mygo.VibrancyGlassClear
	default:
		return mygo.VibrancyNone
	}
}

// KarasInitialVibrancy reads ~/.config/karas/settings.jsonc once before creating
// the main NSWindow so saved vibrancy/Liquid Glass is active from frame 0.
func KarasInitialVibrancy() mygo.Vibrancy {
	if !karasMode() {
		return VbMainVibrancy()
	}
	path := filepath.Join(karasConfigDir(), "settings.jsonc")
	raw, err := os.ReadFile(path)
	if err != nil {
		return VbMainVibrancy()
	}
	cfg, issue := karasInspectConfig(string(raw))
	if issue != "" {
		return VbMainVibrancy()
	}
	return karasVibrancyFor(cfg.Window.Material)
}

func (a *App) karasGlassMaterial() string {
	if !karasMode() {
		return "none"
	}
	st := a.karasSettings()
	st.ensureLoaded(a)
	if st.cfg.Window.Material == "" {
		return "none"
	}
	return st.cfg.Window.Material
}

func (a *App) karasGlassOpacity() float32 {
	st := a.karasSettings()
	st.ensureLoaded(a)
	op := st.cfg.Window.Opacity
	if op < 0.35 || op > 1.0 {
		op = 0.78
	}
	return float32(op)
}

func (a *App) karasGlassActive(c *ui.Context) bool {
	if !karasMode() {
		return false
	}
	mat := a.karasGlassMaterial()
	if mat == "none" || mat == "" {
		return false
	}
	if c != nil && c.Vibrancy() {
		return true
	}
	return runtime.GOOS == "darwin" || runtime.GOOS == "windows"
}

// karasSyncVibrancy applies window.material and window backing color live to the
// native NSWindow whenever theme or glass settings change.
func (a *App) karasSyncVibrancy() {
	if !karasMode() || a.win == nil || !mygo.App.IsReady() {
		return
	}
	st := a.karasSettings()
	st.ensureLoaded(a)
	mat := st.cfg.Window.Material
	bgKey := st.cfg.Appearance + "|" + st.cfg.Theme + "|" + mat
	if st.lastVibKey == bgKey {
		return
	}
	st.lastVibKey = bgKey
	v := karasVibrancyFor(mat)
	if v != mygo.VibrancyNone {
		a.win.SetBackgroundColor("rgba(0,0,0,0)")
		a.win.SetVibrancy(v)
		return
	}
	a.win.SetVibrancy(mygo.VibrancyNone)
	a.win.SetBackgroundColor(a.WindowBackground())
}

func (a *App) karasRootFill(c *ui.Context, p *theme.Palette) ui.Color {
	if a.karasGlassActive(c) {
		return ui.Transparent
	}
	return vbMicaFill(p.Background, 0)
}

func (a *App) karasSidebarFill(c *ui.Context, p *theme.Palette) ui.Color {
	if !a.karasGlassActive(c) {
		return vbMicaFill(p.Sidebar, .35)
	}
	op := a.karasGlassOpacity()
	switch a.karasGlassMaterial() {
	case "glass", "glass-clear":
		return p.Sidebar.Alpha(min(0.85, op*0.56))
	case "frosted":
		return p.Sidebar.Alpha(min(0.92, op*0.68))
	default: // "sidebar"
		return p.Sidebar.Alpha(min(0.92, op*0.72))
	}
}

func (a *App) karasMainFill(c *ui.Context, p *theme.Palette) (ui.Color, bool) {
	if !a.karasGlassActive(c) {
		if p == paletteLightCanvas || vbMica {
			return p.Background, true
		}
		return ui.Color{}, false
	}
	op := a.karasGlassOpacity()
	switch a.karasGlassMaterial() {
	case "sidebar":
		// Classic macOS sidebar vibrancy: main conversation canvas stays solid & crisp.
		return p.Background, true
	case "glass-clear":
		return p.Background.Alpha(min(0.88, op*0.76)), true
	case "glass":
		return p.Background.Alpha(min(0.94, op*0.88)), true
	default: // "frosted"
		return p.Background.Alpha(op), true
	}
}

func (a *App) karasUIFont() string {
	if !karasMode() {
		return ""
	}
	st := a.karasSettings()
	st.ensureLoaded(a)
	f := strings.TrimSpace(st.cfg.UI.Font)
	if f == "" || strings.EqualFold(f, "system") || strings.EqualFold(f, "default") {
		return ""
	}
	return f
}

func (a *App) karasUIFontSize() float64 {
	if !karasMode() {
		return 0
	}
	st := a.karasSettings()
	st.ensureLoaded(a)
	if st.cfg.UI.FontSize >= 10 && st.cfg.UI.FontSize <= 22 {
		return float64(st.cfg.UI.FontSize)
	}
	return 13
}

func (a *App) karasTermFont() string {
	if !karasMode() {
		return ""
	}
	st := a.karasSettings()
	st.ensureLoaded(a)
	return strings.TrimSpace(st.cfg.Terminal.Font)
}

func (a *App) karasTermFontSize() float32 {
	if !karasMode() {
		return 0
	}
	st := a.karasSettings()
	st.ensureLoaded(a)
	if st.cfg.Terminal.FontSize >= 8 && st.cfg.Terminal.FontSize <= 32 {
		return float32(st.cfg.Terminal.FontSize)
	}
	return 14
}

func (a *App) karasTermLineHeight() float64 {
	if !karasMode() {
		return ga1LineHeight
	}
	st := a.karasSettings()
	st.ensureLoaded(a)
	if st.cfg.Terminal.LineHeight >= 0.8 && st.cfg.Terminal.LineHeight <= 2.0 {
		return st.cfg.Terminal.LineHeight
	}
	return ga1LineHeight
}

func (a *App) karasTermFontWeight() int {
	if !karasMode() {
		return 400
	}
	st := a.karasSettings()
	st.ensureLoaded(a)
	w := st.cfg.Terminal.FontWeight
	if w >= 200 && w <= 700 {
		return w
	}
	return 400
}

// karasRowPitch computes device-pixel-snapped terminal row height using lh (fallback ga1LineHeight).
func karasRowPitch(size, dpr float32, lh float64) float32 {
	if lh <= 0 {
		lh = ga1LineHeight
	}
	scale := float64(dpr)
	if math.IsNaN(scale) || math.IsInf(scale, 0) || scale <= 0 {
		scale = 1
	}
	return float32(math.Max(1, math.Round(float64(size)*lh*scale)) / scale)
}

// karasWindowBgHex returns the opaque background hex for the saved Karas theme.
func (a *App) karasWindowBgHex() string {
	st := a.karasSettings()
	st.ensureLoaded(a)
	if karasVibrancyFor(st.cfg.Window.Material) != mygo.VibrancyNone {
		return "rgba(0,0,0,0)"
	}
	light := karasPaletteFor(st.cfg.Theme, false).bgHex
	dark := karasPaletteFor(st.cfg.Theme, true).bgHex
	switch st.cfg.Appearance {
	case "light":
		return light
	case "dark":
		return dark
	default:
		return "light-dark(" + light + ", " + dark + ")"
	}
}

// karasParseRawConfig unmarshals JSONC into cfg while preserving defaults for omitted nested fields.
func karasParseRawConfig(stripped string, def karasQuickConfig) (karasQuickConfig, error) {
	if err := json.Unmarshal([]byte(stripped), &def); err != nil {
		return def, err
	}
	if def.UI.Font == "" {
		def.UI.Font = "System"
	}
	if def.UI.FontSize == 0 {
		def.UI.FontSize = 13
	}
	if def.Window.Material == "" {
		def.Window.Material = "none"
	}
	if def.Window.Opacity == 0 {
		def.Window.Opacity = 0.78
	}
	if def.Terminal.FontWeight == 0 {
		def.Terminal.FontWeight = 400
	}
	return def, nil
}
