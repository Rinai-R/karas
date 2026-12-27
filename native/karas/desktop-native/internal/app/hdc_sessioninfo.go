package app

// What Claude Code shows under its prompt box (origin herdr/SessionInfo.tsx):
// the model and its effort, the permission mode when it isn't the default,
// the folder and branch, and how full the context is. Only what the
// transcript says shows; nothing is guessed.

import (
	"fmt"
	"math"
	"strconv"
	"strings"

	"github.com/egoist/mygo/ui"

	"github.com/yetone/alma/desktop-native/internal/herdr"
	"github.com/yetone/alma/desktop-native/internal/i18n"
	"github.com/yetone/alma/desktop-native/internal/theme"
)
var (
	hdcEfforts = map[string]string{"low": "low effort", "medium": "medium effort", "high": "high effort",
		"xhigh": "extra high effort", "max": "max effort", "ultra": "ultra effort", "persistent": "persistent mode", "auto": "auto effort"}
	hdcModes = map[string]string{"plan": "plan mode", "acceptEdits": "accept edits", "bypassPermissions": "bypass permissions",
		"auto": "auto mode", "dontAsk": "don't ask"}
)

// hdcThousands is toLocaleString for an integer: 123,456.
func hdcThousands(n int) string {
	s := strconv.Itoa(n)
	neg := strings.HasPrefix(s, "-")
	s = strings.TrimPrefix(s, "-")
	var b strings.Builder
	for i, r := range s {
		if i > 0 && (len(s)-i)%3 == 0 {
			b.WriteByte(',')
		}
		b.WriteRune(r)
	}
	if neg {
		return "-" + b.String()
	}
	return b.String()
}

// What Claude Code shows under its prompt box no longer sits in a band of
// its own under the composer: the model and the permission mode ride in
// the composer's tool row (hdcComposerInfo), how full the context is by
// the send button (hdcContextMeter), and the branch and folder go up to
// the title (hdcBranch), so the composer reads as one quiet box.

// hdcComposerInfo is the model · effort after the attach button, for an
// agent whose model the chat can't pick from its list (Claude Code's and
// Codex's are the pickers, hdc_picker.go). With onModel, the model takes a
// click, which sends the agent's own /model, so switching needs no typing
// (Discord: -。-).
//
// Before the transcript names a model (a new session: Codex writes nothing
// until the first message) the chip still shows, as "Model", wherever it
// takes a click, so the model can be picked before anything is sent
// (X: @hanyitim).
func hdcComposerInfo(c *ui.Context, p *theme.Palette, st *herdr.AgentSettings, onModel func()) {
	if st == nil {
		st = &herdr.AgentSettings{}
	}
	// Before the first reply, what the session was started with (its
	// --model, ANTHROPIC_MODEL, settings model and effortLevel).
	model, effort := st.CurrentModel(), st.CurrentEffort()
	if model != "" || onModel != nil {
		name := herdr.ModelDisplayName(model)
		level := ""
		if effort != "" {
			level = effort
			if en, ok := hdcEfforts[effort]; ok {
				level = i18n.T("herdr.info.effort."+effort, en)
			}
		}
		title := i18n.T("herdr.info.model", "Model: {{model}}", "model", model)
		if model == "" {
			name = i18n.T("herdr.info.modelSection", "Model")
			title, level = "", ""
		}
		if level != "" {
			title += "\n" + level
		}
		fg := p.MutedForeground
		var item ui.Element
		if onModel != nil {
			if title != "" {
				title += "\n"
			}
			title += i18n.T("herdr.info.switchModel", "Click to switch model")
			b := ui.ButtonBase(c.Key("hdc-info-model")).AlignItems(ui.Center).Height(22.75).Padding(0, 4.875).MinWidth(39).Shrink(1).
				Radius(radiusMd).Label(name)
			if b.Hovered() {
				b.Background(p.Muted)
				fg = p.Foreground
			}
			if b.Clicked() {
				onModel()
			}
			item = z6Title(c, p, b, title)
		} else {
			item = z6Title(c, p, ui.Row(c.Key("hdc-info-model")).AlignItems(ui.Center).Height(22.75).Padding(0, 4.875).MinWidth(39).Shrink(1), title) // z6: title=, the system tooltip
		}
		item.Children(func() {
			spans := []ui.Span{{Text: name, Color: fg}}
			if level != "" {
				// Chrome's " · " is ~1.5px narrower than ours: tighten it.
				spans = append(spans, ui.Span{Text: " · ", Color: fg.Alpha(.7), LetterSpacing: -.5}, ui.Span{Text: level, Color: fg.Alpha(.7)})
			}
			ui.RichText(c, spans...).FontSize(textXs).LineHeight(lhXs).SingleLine().Ellipsis("…").MinWidth(0).Shrink(1).TextAlign(ui.Start)
		})
	}
}

// hdcModeChip is the permission mode, when it isn't the default, after the
// model. When suppressAuto is true, "auto" is skipped because hdcPermChip is
// already showing Auto mode (or fencing a recent switch away from auto).
func hdcModeChip(c *ui.Context, p *theme.Palette, st *herdr.AgentSettings, suppressAuto ...bool) {
	if st == nil {
		return
	}
	if len(suppressAuto) > 0 && suppressAuto[0] && strings.EqualFold(st.PermissionMode, "auto") {
		return
	}
	if st.PermissionMode != "" && st.PermissionMode != "default" && st.PermissionMode != "bypassPermissions" && st.PermissionMode != "dontAsk" && st.PermissionMode != "yolo" && st.PermissionMode != "dangerous" {
		label := st.PermissionMode
		if en, ok := hdcModes[label]; ok {
			label = i18n.T("herdr.info.mode."+label, en)
		}
		item := z6Title(c, p, ui.Row(c.Key("hdc-info-mode")).AlignItems(ui.Center).Gap(3.25).Height(22.75).Padding(0, 4.875).MinWidth(39).Shrink(1),
			i18n.T("herdr.info.modeTitle", "Permission mode: {{mode}}", "mode", label))
		item.Children(func() {
			ui.Icon(c, hdciShieldAlert).Size(9.75, 9.75).TextColor(p.MutedForeground).Shrink(0)
			ui.Text(c, label).FontSize(textXs).LineHeight(lhXs).TextColor(p.MutedForeground).SingleLine().Ellipsis("…").MinWidth(0).Shrink(1)
		})
	}
}

// hdcResolveContextWindow resolves the session's max context window from live
// transcript metadata first, then the agent's model catalog (/api/herdr/models),
// then well-known Claude context suffixes.
func hdcResolveContextWindow(st *herdr.AgentSettings, opts herdr.AgentLaunch) int {
	if st != nil && st.ContextWindow > 0 {
		return st.ContextWindow
	}
	model := ""
	if st != nil {
		model = st.CurrentModel()
	}
	if model == "" {
		model = opts.CurrentModel
	}
	if cw := opts.ContextWindowOf(model); cw > 0 {
		return cw
	}
	low := strings.ToLower(strings.TrimSpace(model))
	if strings.Contains(low, "[1m]") {
		return 1_000_000
	}
	if strings.HasPrefix(low, "claude-") || low == "opus" || low == "sonnet" || low == "haiku" {
		return 200_000
	}
	return 0
}

// hdcContextSummary builds the human-readable current / max context readout,
// percentage, and detailed tooltip.
func hdcContextSummary(tokens, maxCtx int, canCompact bool) (short string, pct float64, tip string) {
	if maxCtx > 0 {
		pct = float64(tokens) / float64(maxCtx) * 100
		usedLabel := "0"
		if tokens > 0 {
			usedLabel = herdr.CompactTokens(tokens)
		}
		short = usedLabel + " / " + herdr.CompactTokens(maxCtx)
		pctInt := int(math.Floor(pct + 0.5))
		tip = karasTr(
			fmt.Sprintf("Context: %s / %s tokens (%d%%)", hdcThousands(tokens), hdcThousands(maxCtx), pctInt),
			fmt.Sprintf("上下文：%s / %s tokens (%d%%)", hdcThousands(tokens), hdcThousands(maxCtx), pctInt),
		)
	} else if tokens > 0 {
		short = herdr.CompactTokens(tokens)
		tip = i18n.T("herdr.info.contextTitle", "Context in use: {{tokens}} tokens (as of the latest reply)", "tokens", hdcThousands(tokens))
	}
	if canCompact {
		if tip != "" {
			tip += "\n"
		}
		tip += i18n.T("herdr.info.compact", "Click to compact the context")
	}
	return short, pct, tip
}

// hdcHeaderContextPill draws a clear, eye-level Current / Max context indicator
// with a mini progress bar in the chat header bar right before the Chat/Terminal
// switcher. Clicking it triggers /compact when the agent is idle.
func hdcHeaderContextPill(c *ui.Context, p *theme.Palette, st *herdr.AgentSettings, opts herdr.AgentLaunch, onCompact func()) ui.Element {
	tokens := 0
	if st != nil {
		tokens = st.ContextTokens
	}
	maxCtx := hdcResolveContextWindow(st, opts)
	if tokens == 0 && maxCtx == 0 {
		return ui.Element{}
	}
	short, pct, tip := hdcContextSummary(tokens, maxCtx, onCompact != nil)
	tierCol := cvGaugeTier(p, pct)
	barCol := tierCol
	if pct < 50 {
		barCol = p.Primary.Alpha(0.75)
	}
	textCol := p.Foreground.Alpha(0.85)
	if pct >= 75 {
		textCol = tierCol
	}

	var pill ui.Element
	if onCompact != nil {
		b := ui.ButtonBase(c.Key("hdc-head-ctx")).Height(24).Padding(0, 8).Gap(6).Radius(6).
			AlignItems(ui.Center).Shrink(0).
			Background(p.Muted.Alpha(0.45)).Border(1, p.Border.Alpha(0.75)).
			Label(karasTr("Context ", "上下文 ") + short)
		if b.Hovered() {
			b.Background(p.Muted.Alpha(0.85)).Border(1, p.Border)
			textCol = p.Foreground
		}
		b.Transition(colorFade(hoverDuration))
		if b.Clicked() {
			onCompact()
		}
		pill = z6Title(c, p, b, tip)
	} else {
		r := ui.Row(c.Key("hdc-head-ctx")).Height(24).Padding(0, 8).Gap(6).Radius(6).
			AlignItems(ui.Center).Shrink(0).
			Background(p.Muted.Alpha(0.45)).Border(1, p.Border.Alpha(0.75))
		pill = z6Title(c, p, r, tip)
	}

	pill.Children(func() {
		if maxCtx > 0 {
			// Mini progress bar showing current / max context ratio
			const trackW = float32(34)
			fillW := float32(max(0, min(100, pct))) / 100 * trackW
			if tokens > 0 && fillW < 2 {
				fillW = 2
			}
			ui.Box(c.Key("bar")).Width(trackW).Height(4).Radius(2).Background(p.Foreground.Alpha(0.14)).Shrink(0).Children(func() {
				if fillW > 0 {
					ui.Box(c.Key("fill")).Absolute().Left(0).Top(0).Bottom(0).Width(fillW).Radius(2).Background(barCol)
				}
			})
		} else {
			ui.Icon(c.Key("ic"), hdciLayers).Size(10, 10).TextColor(p.MutedForeground).Shrink(0)
		}
		ui.Text(c.Key("txt"), short).FontSize(11.5).LineHeight(14.0 / 11.5).FontFeatures("tnum").FontWeight(500).TextColor(textCol).NoWrap()
		if maxCtx > 0 && tokens > 0 {
			pctInt := int(math.Floor(pct + 0.5))
			pctCol := p.MutedForeground
			if pct >= 50 {
				pctCol = tierCol
			}
			ui.Text(c.Key("pct"), fmt.Sprintf("%d%%", pctInt)).FontSize(11).LineHeight(14.0 / 11.0).FontFeatures("tnum").TextColor(pctCol).NoWrap()
		}
	})
	return pill
}
const hdcBranchMinW = 39

// hdcBranch is the session's branch beside the title, the folder in its
// tooltip; with no branch, the folder stays in the title's tooltip only.
func hdcBranch(c *ui.Context, p *theme.Palette, st *herdr.AgentSettings, home string) bool {
	if st == nil || st.Cwd == "" || st.GitBranch == "" {
		return false
	}
	title := i18n.T("herdr.info.branch", "Git branch: {{branch}}", "branch", st.GitBranch) + "\n" + herdr.AbbreviateHome(st.Cwd, home)
	item := z6Title(c, p, ui.Row(c.Key("hdc-branch")).AlignItems(ui.Center).Gap(3.25).MinWidth(hdcBranchMinW).Shrink(2), title)
	item.Children(func() {
		ui.Icon(c, hdciGitBranch).Size(9.75, 9.75).TextColor(p.MutedForeground).Shrink(0)
		ui.Text(c, st.GitBranch).FontSize(textXs).LineHeight(lhXs).TextColor(p.MutedForeground).SingleLine().Ellipsis("…").MinWidth(0).Shrink(1)
	})
	return true
}
