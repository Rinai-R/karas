package app

import (
	"bytes"
	"encoding/json"
	"image/png"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/egoist/mygo/ui"

	"github.com/yetone/alma/desktop-native/internal/herdr"
	"github.com/yetone/alma/desktop-native/internal/i18n"
	"github.com/yetone/alma/desktop-native/internal/theme"
)

func TestKarasOpenUIAndRelativeTempImages(t *testing.T) {
	// 1. Safe OpenUI parsing & Alma-palette native card rendering
	src := `
root = Card("下周开发计划", [b, tbl, f])
b = Badge("优先级已确认", "success")
tbl = Table(["优先级", "模块"], [["P0", "Karas"]])
f = Form("plan", [Choice("focus", "方向", ["架构", "动效"], true)], "确认")
`
	card, err := karasParseOpenUI(src)
	if err != nil {
		t.Fatalf("karasParseOpenUI: %v", err)
	}
	if _, err := karasParseOpenUI(`root = Card("x", [Script("1")])`); err == nil {
		t.Fatal("accepted disallowed component")
	}

	// 2. OpenUI echo parsing (user bubble renders confirmation pill instead of raw JSON)
	echo, ok := karasParseOpenUIEcho(`OpenUI {"type":"openui.submit","messageId":"m1","blockLine":1,"form":"plan","label":"确认","values":{"focus":"架构"}}`)
	if !ok || echo.Label != "确认" || echo.Values["focus"] != "架构" {
		t.Fatalf("unexpected echo: %+v, ok=%v", echo, ok)
	}

	// 3. Relative temp-dir <img> resolution against pane Cwd
	imgs := karasRelativeImages(`<img src="../../../var/folders/8z/7p/T/tmp.1/preview.png" alt="x">`, "/Users/rinai/project")
	if len(imgs) != 1 || imgs[0] != "/var/folders/8z/7p/T/tmp.1/preview.png" {
		t.Fatalf("unexpected relative images: %v", imgs)
	}

	// 4. Headless render in Alma's Dark theme
	pal := theme.Dark()
	a := New()
	defer a.Close()
	st := karasOUIStateFor("test-card")
	tt := ui.NewTester(func(c *ui.Context) {
		c.SetTheme(pal.UI())
		ui.Column(c).FillWidth().Padding(14).Gap(10).Children(func() {
			a.karasRenderOpenUICard(c, pal, card, st, 1)
			karasRenderOpenUIEcho(c, pal, echo)
		})
	}, 640, 480)
	tt.Frame()
	if !tt.HasText("下周开发计划") || !tt.HasText("优先级已确认") || !tt.HasText("确认") {
		t.Fatalf("missing OpenUI rendered texts: %v", tt.Texts())
	}
}


func TestKarasSidebarAndOriginalSettings(t *testing.T) {
	t.Setenv("KARAS_NATIVE", "1")
	cfgDir := t.TempDir()
	t.Setenv("KARAS_CONFIG_HOME", cfgDir)
	i18n.SetLanguage("zh-CN")

	// 1. JSONC validation accepts comments + trailing commas and rejects invalid keys/ranges.
	validJSONC := "// karas settings\n{\n  \"appearance\": \"dark\",\n  \"theme\": \"catppuccin-mocha\",\n  \"sidebar\": { \"width\": 280 },\n  \"terminal\": { \"font\": \"JetBrains Mono\", \"fontSize\": 14, \"lineHeight\": 1.2, \"fontWeight\": 400 },\n  \"paneGap\": 8,\n  \"voice\": { \"enabled\": false, \"language\": \"zh-CN\", \"mode\": \"hold\" },\n}\n"
	parsed, issue := karasInspectConfig(validJSONC)
	if issue != "" || parsed.Theme != "catppuccin-mocha" || parsed.Sidebar.Width != 280 {
		t.Fatalf("expected valid JSONC, got parsed=%+v issue=%q", parsed, issue)
	}
	if _, bad := karasInspectConfig(`{"unknownKey": true}`); bad == "" {
		t.Fatal("expected unknown key rejection")
	}
	if _, bad := karasInspectConfig(`{"sidebar": {"width": 999}}`); bad == "" {
		t.Fatal("expected out-of-range sidebar.width rejection")
	}

	// 2. Render Karas Settings modal (Home + Theme + Config) and Bots + Chats sidebar sections headlessly.
	a := New()
	defer a.Close()
	pal := theme.Dark()
	a.KarasOpenSettings("home")
	tt := ui.NewTester(func(c *ui.Context) {
		c.SetTheme(pal.UI())
		ui.Box(c).Fill().Children(func() {
			a.karasBotsSection(c, pal, hdsSel{})
			a.karasChatsHeader(c, pal, hdsSel{})
			a.karasSettingsOverlay(c, pal)
		})
	}, 960, 720)
	tt.Frame()
	for _, want := range []string{"Bots", "新建 Bot", "对话", "外观", "主题", "语言", "编辑配置文件", "settings.jsonc"} {
		if !tt.HasText(want) {
			t.Errorf("missing expected Karas UI text %q in %v", want, tt.Texts())
		}
	}

	// Advance frames so enter spring settles, then drill into Theme picker and verify slide transition.
	tt.Advance(600 * time.Millisecond)
	if err := tt.Click("主题"); err != nil {
		t.Fatalf("click 主题: %v", err)
	}
	if !tt.FramePending() {
		t.Fatal("expected drill-in page slide animation to schedule frames")
	}
	tt.Advance(300 * time.Millisecond)
	if !tt.HasText("Catppuccin Mocha") || !tt.HasText("Paper") {
		t.Fatalf("missing theme presets in %v", tt.Texts())
	}
	// Close settings and confirm exit presence keeps modal mounted while animating out, then unmounts cleanly.
	a.karasSettings().open = false
	tt.Frame()
	if !a.karasSettings().pres.leaving {
		t.Fatal("expected settings exit presence animation to run before unmount")
	}
	tt.Advance(350 * time.Millisecond)
	if a.karasSettings().pres.leaving {
		t.Fatal("expected settings exit animation to finish within 350ms")
	}

	// Verify Boards and Legion tabs are hidden from right dock in Karas mode.
	art := &artState{hd: true, boardVisible: true, legionVisible: true}
	for _, tab := range art.tabs() {
		if tab.id == artTabBoard || tab.id == artTabLegion {
			t.Fatalf("expected %q hidden in Karas mode", tab.id)
		}
	}
}

func TestKarasNoMoreInAgentAndNoAlmaKeywords(t *testing.T) {
	t.Setenv("KARAS_NATIVE", "1")
	t.Setenv("ALMA_NATIVE_PREFS", filepath.Join(t.TempDir(), "ui-prefs.json"))
	i18n.SetLanguage("zh-CN")

	a := New()
	defer a.Close()
	pal := theme.Dark()

	// 1. Model picker dropdown must NEVER show "More in <agent>…" / "在 <agent> 里选更多…" for any coding agent.
	opts := herdr.AgentLaunch{
		Models:  []herdr.AgentModelOption{{ID: "m1", Label: "Model One"}},
		Efforts: []string{"low", "medium", "high"},
	}
	for _, ag := range []string{"omp", "codex", "pi", "claude", "agy", "grok"} {
		pane := herdr.ChatPane{ID: "p-" + ag, Agent: ag, Cwd: "/tmp", AgentStatus: "idle"}
		ps := &hdcPaneSt{sel: &hdcSel{HostID: "local", Backend: herdr.NewChatBackend("local", "http://127.0.0.1:1"), Pane: pane}}
		d := &hdcDraft{}
		d.picker.opts = opts
		d.picker.askFor = "local\x00" + ag + "\x00/tmp"
		d.picker.askAt = time.Now()
		d.picker.mpop.open = true
		tt := ui.NewTester(func(c *ui.Context) {
			c.SetTheme(pal.UI())
			ui.Box(c).Fill().Children(func() {
				a.hdcModelPickers(c, pal, ps, d, pane, &herdr.AgentSettings{Model: "m1", Effort: "high", Cwd: "/tmp"}, func() {}, func() {}, func(string) {})
			})
		}, 800, 600)
		tt.Frame()
		for _, txt := range tt.Texts() {
			low := strings.ToLower(txt)
			if strings.Contains(txt, "里选更多") || strings.Contains(low, "more in ") {
				t.Fatalf("agent %q still shows More-in-agent action: %q", ag, txt)
			}
		}
	}

	// 2. Window title and About page must contain zero "Alma" strings.
	if got := a.ux22WindowTitle(); strings.Contains(strings.ToLower(got), "alma") || got != "Karas" {
		t.Fatalf("unexpected window title: %q", got)
	}
	a.KarasOpenSettings("about")
	ttAbout := ui.NewTester(func(c *ui.Context) {
		c.SetTheme(pal.UI())
		ui.Box(c).Fill().Children(func() { a.karasSettingsOverlay(c, pal) })
	}, 960, 720)
	ttAbout.Frame()
	for _, txt := range ttAbout.Texts() {
		if strings.Contains(strings.ToLower(txt), "alma") {
			t.Fatalf("About page still contains Alma keyword: %q", txt)
		}
	}

	// 3. All 4 embedded i18n locale catalogs must contain zero "alma" string values and no moreModels keys.
	localesDir := filepath.Join("..", "i18n", "locales")
	for _, name := range []string{"en.json", "zh.json", "ja.json", "ru.json"} {
		raw, err := os.ReadFile(filepath.Join(localesDir, name))
		if err != nil {
			t.Fatalf("read %s: %v", name, err)
		}
		var root any
		if err := json.Unmarshal(raw, &root); err != nil {
			t.Fatalf("parse %s: %v", name, err)
		}
		var walk func(any, string)
		walk = func(v any, path string) {
			switch x := v.(type) {
			case map[string]any:
				for k, val := range x {
					if k == "moreModels" || k == "moreModelsAgent" {
						t.Errorf("%s still contains removed key %s.%s", name, path, k)
					}
					walk(val, path+"."+k)
				}
			case string:
				if strings.Contains(strings.ToLower(x), "alma") {
					t.Errorf("%s %s still contains Alma keyword: %q", name, path, x)
				}
			}
		}
		walk(root, "")
	}
}

func TestKarasOmpIconBotsWorkersContextPillAndTrayAlpha(t *testing.T) {
	t.Setenv("KARAS_NATIVE", "1")
	cfgDir := t.TempDir()
	t.Setenv("KARAS_CONFIG_HOME", cfgDir)
	i18n.SetLanguage("zh-CN")

	// 1. OMP uses its own Oh My Pi SVG distinct from Pi.
	if hdsOmpSVG == nil || hdsOmpMutedSVG == nil || hdsOmpSVG == hdsPiSVG || hdsOmpMutedSVG == hdsPiMutedSVG {
		t.Fatalf("expected distinct OMP SVGs from Pi")
	}

	// 2. macOS tray template PNG must have transparent corners (alpha=0) and opaque feather body.
	img, err := png.Decode(bytes.NewReader(menusTrayTemplate))
	if err != nil {
		t.Fatalf("decode menusTrayTemplate: %v", err)
	}
	if _, _, _, a0 := img.At(0, 0).RGBA(); a0 != 0 {
		t.Fatalf("expected transparent corner on macOS template tray icon, got alpha=%d", a0>>8)
	}
	opaquePx := 0
	b := img.Bounds()
	for y := b.Min.Y; y < b.Max.Y; y++ {
		for x := b.Min.X; x < b.Max.X; x++ {
			if _, _, _, a := img.At(x, y).RGBA(); a>>8 >= 240 {
				opaquePx++
			}
		}
	}
	if opaquePx < 50 {
		t.Fatalf("expected visible feather pixels in tray icon, got opaquePx=%d", opaquePx)
	}

	// 3. Bots sidebar: home:true main session must NOT appear as a child row; only home:false worker appears.
	wsJSON := `{
	  "id": "w1",
	  "bots": [{"id": "b1", "name": "ATRI"}],
	  "sessions": [
	    {"id": "s1", "title": "ATRI", "owner": "b1", "home": true, "agent": "omp", "address": "t1n", "created": 200},
	    {"id": "s2", "title": "Fix bug", "owner": "b1", "home": false, "agent": "omp", "address": "t1k", "created": 100}
	  ]
	}`
	if err := os.WriteFile(filepath.Join(cfgDir, "workspace.json"), []byte(wsJSON), 0o600); err != nil {
		t.Fatal(err)
	}
	a := New()
	defer a.Close()
	pal := theme.Dark()
	sel := hdsSel{
		State: herdr.State{
			Snapshot: herdr.Snapshot{
				Panes: []herdr.Pane{
					{ID: "hc:t1n", Agent: "omp", Title: "π - project"},
					{ID: "hc:t1k", Agent: "omp", Title: "worker-task", TurnTitle: "Worker Task A"},
				},
			},
		},
	}
	tt := ui.NewTester(func(c *ui.Context) {
		c.SetTheme(pal.UI())
		ui.Column(c).Width(260).Children(func() { a.karasBotsSection(c, pal, sel) })
	}, 300, 300)
	tt.Frame()
	if !tt.HasText("ATRI") || !tt.HasText("Worker Task A") {
		t.Fatalf("expected ATRI and worker child row, got %v", tt.Texts())
	}
	if tt.HasText("π - project") {
		t.Fatalf("home main session should NOT appear as child row under Bot, got %v", tt.Texts())
	}

	// 4. Current / Max context header pill shows both used and max context, and persists as 0 / 1M after compaction.
	opts := herdr.AgentLaunch{
		Models: []herdr.AgentModelOption{{ID: "glm-gateway/gemini-4-neon", Label: "Gemini 4 Neon", ContextWindow: 1_000_000}},
	}
	ttCtx := ui.NewTester(func(c *ui.Context) {
		c.SetTheme(pal.UI())
		ui.Row(c).Width(400).Children(func() {
			hdcHeaderContextPill(c, pal, &herdr.AgentSettings{Model: "magpie/glm-gateway/gemini-4-neon", ContextTokens: 722_000}, opts, func() {})
		})
	}, 420, 60)
	ttCtx.Frame()
	if !ttCtx.HasText("722k / 1M") || !ttCtx.HasText("72%") {
		t.Fatalf("expected 722k / 1M and 72%% in header context pill, got %v", ttCtx.Texts())
	}
	ttZero := ui.NewTester(func(c *ui.Context) {
		c.SetTheme(pal.UI())
		ui.Row(c).Width(400).Children(func() {
			hdcHeaderContextPill(c, pal, &herdr.AgentSettings{Model: "glm-gateway/gemini-4-neon", ContextTokens: 0}, opts, func() {})
		})
	}, 420, 60)
	ttZero.Frame()
	if !ttZero.HasText("0 / 1M") {
		t.Fatalf("expected 0 / 1M after compaction, got %v", ttZero.Texts())
	}

	// 5. Relative <img> path inside a Herdr reply resolves against pane CWD with zero red error banner.
	a.hdcRenderCwd = "/Users/rinai/project"
	resolved, local, errMsg := a.w5ImgRef("../../../var/folders/8z/tmp/preview.png")
	a.hdcRenderCwd = ""
	if errMsg != "" || !local || resolved != "/var/folders/8z/tmp/preview.png" {
		t.Fatalf("expected clean resolved path without error, got resolved=%q local=%v err=%q", resolved, local, errMsg)
	}
}

func TestKarasThemesGlassAndTypographySettings(t *testing.T) {
	t.Setenv("KARAS_NATIVE", "1")
	cfgDir := t.TempDir()
	t.Setenv("KARAS_CONFIG_HOME", cfgDir)
	i18n.SetLanguage("zh-CN")

	// 1. Validate new window + ui JSONC schema and bounds.
	cfgText := `{
	  "appearance": "dark",
	  "theme": "catppuccin-mocha",
	  "window": { "material": "glass", "opacity": 0.72 },
	  "ui": { "font": "PingFang SC", "fontSize": 14 },
	  "sidebar": { "width": 272 },
	  "terminal": { "font": "SF Mono", "fontSize": 15, "lineHeight": 1.35, "fontWeight": 500 },
	  "paneGap": 8,
	  "voice": { "enabled": false, "language": "zh-CN", "mode": "hold" }
	}`
	parsed, issue := karasInspectConfig(cfgText)
	if issue != "" {
		t.Fatalf("expected valid config, got issue=%q", issue)
	}
	if parsed.Window.Material != "glass" || parsed.Window.Opacity != 0.72 || parsed.UI.Font != "PingFang SC" || parsed.UI.FontSize != 14 {
		t.Fatalf("unexpected parsed window/ui config: %+v", parsed)
	}
	if _, bad := karasInspectConfig(`{"window":{"material":"invalid"}}`); bad == "" {
		t.Fatal("expected invalid window.material rejection")
	}
	if _, bad := karasInspectConfig(`{"window":{"opacity":0.1}}`); bad == "" {
		t.Fatal("expected out-of-range window.opacity rejection")
	}
	if _, bad := karasInspectConfig(`{"ui":{"fontSize":99}}`); bad == "" {
		t.Fatal("expected out-of-range ui.fontSize rejection")
	}
	if err := os.WriteFile(filepath.Join(cfgDir, "settings.jsonc"), []byte(cfgText), 0o600); err != nil {
		t.Fatal(err)
	}

	// 2. Verify all 7 themes have authentic distinct palettes.
	seenBg := map[ui.Color]string{}
	for _, pr := range karasThemePresets {
		b := karasPaletteFor(pr.ID, !pr.Light)
		if b.pal == nil || b.ui == nil {
			t.Fatalf("nil palette for theme %q", pr.ID)
		}
		if prev, dup := seenBg[b.pal.Background]; dup {
			t.Fatalf("theme %q shares identical background with %q", pr.ID, prev)
		}
		seenBg[b.pal.Background] = pr.ID
	}

	// 3. Verify live wiring of Catppuccin palette, Glass opacity fills, UI font/size, and Terminal face/weight/lineHeight.
	a := New()
	defer a.Close()
	if got := a.uiCodeFont(); got != "SF Mono" {
		t.Fatalf("expected uiCodeFont SF Mono, got %q", got)
	}
	if got := a.karasUIFont(); got != "PingFang SC" {
		t.Fatalf("expected karasUIFont PingFang SC, got %q", got)
	}
	if got := a.karasUIFontSize(); got != 14 {
		t.Fatalf("expected karasUIFontSize 14, got %v", got)
	}
	face := a.n3bFace()
	if face.size != 15 || face.lineHeight != 1.35 || face.weight != 500 || !strings.Contains(face.family, "SF Mono") {
		t.Fatalf("unexpected n3bFace: %+v", face)
	}
	catPal := karasPaletteFor("catppuccin-mocha", true).pal
	if sideCol := a.karasSidebarFill(nil, catPal); sideCol.A >= 255 {
		t.Fatalf("expected translucent sidebar fill in glass mode, got alpha=%d", sideCol.A)
	}
	if mainCol, ok := a.karasMainFill(nil, catPal); !ok || mainCol.A >= 255 {
		t.Fatalf("expected translucent main fill in glass mode, got ok=%v alpha=%d", ok, mainCol.A)
	}

	// 4. Verify external/AI edits to settings.jsonc hot-reload live and record version history,
	// while keeping the GUI Settings Home page clean and minimal.
	updated := `{
	  "appearance": "dark",
	  "theme": "ink",
	  "window": { "material": "frosted", "opacity": 0.65 },
	  "ui": { "font": "Inter", "fontSize": 15 },
	  "sidebar": { "width": 280 },
	  "terminal": { "font": "Menlo", "fontSize": 16, "lineHeight": 1.4, "fontWeight": 600 },
	  "paneGap": 8,
	  "voice": { "enabled": false, "language": "zh-CN", "mode": "hold" }
	}`
	parsed2, issue2 := karasInspectConfig(updated)
	if issue2 != "" {
		t.Fatalf("unexpected issue2: %q", issue2)
	}
	a.karasSettings().reloadExternal(a, updated, parsed2, time.Now())
	if a.karasGlassMaterial() != "frosted" || a.karasUIFont() != "Inter" || a.karasUIFontSize() != 15 || a.uiCodeFont() != "Menlo" {
		t.Fatalf("external reload did not apply live: mat=%q ui=%q sz=%v code=%q", a.karasGlassMaterial(), a.karasUIFont(), a.karasUIFontSize(), a.uiCodeFont())
	}
	if len(a.karasSettings().versions) == 0 {
		t.Fatal("expected external/AI settings.jsonc edit to record previous version for rollback")
	}
	a.KarasOpenSettings("home")
	tt := ui.NewTester(func(c *ui.Context) {
		p := a.palette(c)
		ui.Box(c).Fill().Children(func() { a.karasSettingsOverlay(c, p) })
	}, 960, 720)
	tt.Frame()
	if tt.HasText("窗口材质") || tt.HasText("字体与排版") {
		t.Fatalf("expected minimalist Settings home page without extra GUI sub-pages: %v", tt.Texts())
	}
	if !tt.HasText("Ink") || !tt.HasText("settings.jsonc") {
		t.Fatalf("missing expected minimalist Settings rows: %v", tt.Texts())
	}
}