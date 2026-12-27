package app

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode"

	"github.com/egoist/mygo/ui"
	"github.com/egoist/mygo/ui/markdown"

	"github.com/yetone/alma/desktop-native/internal/theme"
)

// Karas OpenUI native renderer integrated directly into Alma's Markdown pipeline
// using Alma's exact *theme.Palette and mygo/ui primitives.

type karasOUINode struct {
	Kind string
	Args []any
}

var karasOUIAllowed = map[string]bool{
	"Card": true, "Text": true, "Badge": true, "KPI": true, "Table": true,
	"LineChart": true, "BarChart": true, "Steps": true, "Timeline": true,
	"Grid": true, "Tabs": true, "Tab": true, "Form": true, "Button": true,
	"Input": true, "Choice": true, "Select": true, "Checkbox": true,
}

func karasParseOpenUI(source string) (*karasOUINode, error) {
	src := strings.TrimSpace(source)
	if src == "" || len(src) > 64*1024 {
		return nil, errors.New("invalid openui size")
	}
	bodies := map[string]string{}
	for _, raw := range strings.Split(strings.ReplaceAll(src, "\r\n", "\n"), "\n") {
		line := strings.TrimSpace(raw)
		if line == "" {
			continue
		}
		k, v, ok := strings.Cut(line, "=")
		if !ok {
			return nil, errors.New("expected binding line")
		}
		name := strings.TrimSpace(k)
		if !karasOUIIdent(name) {
			return nil, fmt.Errorf("invalid identifier %q", name)
		}
		bodies[name] = strings.TrimSpace(v)
	}
	if _, ok := bodies["root"]; !ok {
		return nil, errors.New("missing root")
	}

	resolved := map[string]any{}
	visiting := map[string]bool{}
	budget := 400

	var resolve func(name string) (any, error)
	resolve = func(name string) (any, error) {
		if v, ok := resolved[name]; ok {
			return v, nil
		}
		if visiting[name] {
			return nil, errors.New("cyclic reference")
		}
		body, ok := bodies[name]
		if !ok {
			return nil, fmt.Errorf("unknown binding %q", name)
		}
		visiting[name] = true
		defer delete(visiting, name)

		toks, err := karasOUITokenize(body)
		if err != nil {
			return nil, err
		}
		p := &karasOUIParser{toks: toks, resolve: resolve, budget: &budget}
		val, err := p.parseValue()
		if err != nil {
			return nil, err
		}
		if p.pos != len(toks) {
			return nil, errors.New("trailing tokens")
		}
		resolved[name] = val
		return val, nil
	}

	root, err := resolve("root")
	if err != nil {
		return nil, err
	}
	card, ok := root.(*karasOUINode)
	if !ok || card.Kind != "Card" {
		return nil, errors.New("root must be Card")
	}
	return card, nil
}

type karasOUIParser struct {
	toks    []string
	pos     int
	resolve func(string) (any, error)
	budget  *int
}

func (p *karasOUIParser) parseValue() (any, error) {
	if p.pos >= len(p.toks) {
		return nil, errors.New("unexpected end")
	}
	*p.budget--
	if *p.budget < 0 {
		return nil, errors.New("budget exceeded")
	}
	tok := p.toks[p.pos]
	p.pos++
	switch {
	case tok == "[":
		return p.parseList("]")
	case tok == "true":
		return true, nil
	case tok == "false":
		return false, nil
	case tok == "null":
		return nil, errors.New("null disallowed")
	case len(tok) > 0 && tok[0] == '"':
		var s string
		if err := json.Unmarshal([]byte(tok), &s); err != nil {
			return nil, err
		}
		return s, nil
	case len(tok) > 0 && (tok[0] == '-' || (tok[0] >= '0' && tok[0] <= '9')):
		f, err := strconv.ParseFloat(tok, 64)
		if err != nil || math.IsNaN(f) || math.IsInf(f, 0) {
			return nil, errors.New("invalid number")
		}
		return f, nil
	case karasOUIIdent(tok):
		if p.pos < len(p.toks) && p.toks[p.pos] == "(" {
			if !karasOUIAllowed[tok] {
				return nil, fmt.Errorf("disallowed component %q", tok)
			}
			p.pos++
			args, err := p.parseList(")")
			if err != nil {
				return nil, err
			}
			return &karasOUINode{Kind: tok, Args: args}, nil
		}
		return p.resolve(tok)
	default:
		return nil, fmt.Errorf("unexpected token %q", tok)
	}
}

func (p *karasOUIParser) parseList(end string) ([]any, error) {
	var out []any
	for p.pos < len(p.toks) && p.toks[p.pos] != end {
		v, err := p.parseValue()
		if err != nil {
			return nil, err
		}
		out = append(out, v)
		if p.pos < len(p.toks) && p.toks[p.pos] == "," {
			p.pos++
			continue
		}
		break
	}
	if p.pos >= len(p.toks) || p.toks[p.pos] != end {
		return nil, fmt.Errorf("expected %q", end)
	}
	p.pos++
	return out, nil
}

func karasOUITokenize(s string) ([]string, error) {
	var out []string
	for i := 0; i < len(s); {
		ch := s[i]
		if unicode.IsSpace(rune(ch)) {
			i++
			continue
		}
		if ch == '"' {
			j := i + 1
			for j < len(s) {
				if s[j] == '\\' && j+1 < len(s) {
					j += 2
					continue
				}
				if s[j] == '"' {
					j++
					break
				}
				j++
			}
			if j > len(s) || s[j-1] != '"' {
				return nil, errors.New("unterminated string")
			}
			out = append(out, s[i:j])
			i = j
			continue
		}
		if ch == '(' || ch == ')' || ch == '[' || ch == ']' || ch == ',' {
			out = append(out, string(ch))
			i++
			continue
		}
		if ch == '-' || (ch >= '0' && ch <= '9') {
			j := i + 1
			for j < len(s) && strings.ContainsRune("0123456789.eE+-", rune(s[j])) {
				j++
			}
			out = append(out, s[i:j])
			i = j
			continue
		}
		if (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || ch == '_' {
			j := i + 1
			for j < len(s) && ((s[j] >= 'a' && s[j] <= 'z') || (s[j] >= 'A' && s[j] <= 'Z') || (s[j] >= '0' && s[j] <= '9') || s[j] == '_') {
				j++
			}
			out = append(out, s[i:j])
			i = j
			continue
		}
		return nil, fmt.Errorf("unexpected char %q", ch)
	}
	return out, nil
}

func karasOUIIdent(s string) bool {
	if s == "" {
		return false
	}
	for i, r := range s {
		if i == 0 {
			if !((r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || r == '_') {
				return false
			}
		} else if !((r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '_') {
			return false
		}
	}
	return true
}

type karasOUIState struct {
	tabs       map[string]int
	vals       map[string]map[string]any
	errs       map[string]map[string]string
	submitted  map[string]bool
	submitting map[string]bool
}

var (
	karasOUIMu     sync.Mutex
	karasOUIStates = map[string]*karasOUIState{}
)

func karasOUIStateFor(key string) *karasOUIState {
	karasOUIMu.Lock()
	defer karasOUIMu.Unlock()
	st := karasOUIStates[key]
	if st == nil {
		st = &karasOUIState{
			tabs:       map[string]int{},
			vals:       map[string]map[string]any{},
			errs:       map[string]map[string]string{},
			submitted:  map[string]bool{},
			submitting: map[string]bool{},
		}
		karasOUIStates[key] = st
	}
	return st
}

// karasOpenUISubmitInfo parses a user-bubble echo `OpenUI {"type":"openui.submit",...}`.
type karasOpenUISubmitInfo struct {
	Type      string         `json:"type"`
	MessageID string         `json:"messageId"`
	BlockLine int            `json:"blockLine"`
	Form      *string        `json:"form"`
	Label     string         `json:"label"`
	Values    map[string]any `json:"values"`
}

func karasParseOpenUIEcho(text string) (*karasOpenUISubmitInfo, bool) {
	t := strings.TrimSpace(text)
	if !strings.HasPrefix(t, "OpenUI {") || len(t) > 8192 {
		return nil, false
	}
	var info karasOpenUISubmitInfo
	if json.Unmarshal([]byte(t[len("OpenUI "):]), &info) != nil || info.Type != "openui.submit" || info.Label == "" {
		return nil, false
	}
	return &info, true
}

// karasRenderOpenUIEcho draws a clean Alma-native confirmation card inside a
// user bubble whenever the user submitted an OpenUI form instead of leaking raw JSON.
func karasRenderOpenUIEcho(c *ui.Context, p *theme.Palette, info *karasOpenUISubmitInfo) {
	ui.Column(c.Key("karas-oui-echo")).Gap(4).Children(func() {
		ui.Row(c.Key("hdr")).Gap(6).AlignItems(ui.Center).Children(func() {
			ui.Icon(c.Key("ok"), luCheck).Size(13, 13).TextColor(msgGreen(p))
			ui.Text(c.Key("lbl"), info.Label).FontSize(13).FontWeight(500).TextColor(p.Foreground)
		})
		if len(info.Values) > 0 {
			for k, v := range info.Values {
				s := strings.TrimSpace(fmt.Sprint(v))
				if s == "" {
					continue
				}
				ui.Row(c.Key("kv-"+k)).Gap(8).AlignItems(ui.Baseline).Children(func() {
					ui.Text(c.Key("k"), k).FontSize(11.5).TextColor(p.MutedForeground)
					ui.Text(c.Key("v"), s).FontSize(12.5).TextColor(p.Foreground.Alpha(.9)).Wrap()
				})
			}
		}
	})
}

// karasOpenUIBlock builds the Markdown Code["openui"] renderer for Alma's native UI.
func (a *App) karasOpenUIBlock(p *theme.Palette) func(c *ui.Context, b *markdown.CodeBlockView) {
	return func(c *ui.Context, b *markdown.CodeBlockView) {
		code := b.Code()
		if b.Open {
			markdown.DefaultCodeBlock(c, b)
			return
		}
		card, err := karasParseOpenUI(code)
		if err != nil {
			markdown.DefaultCodeBlock(c, b)
			return
		}
		st := karasOUIStateFor(fmt.Sprintf("%d:%s", b.Index, code))
		a.karasRenderOpenUICard(c, p, card, st, b.Index+1)
	}
}

func (a *App) karasRenderOpenUICard(c *ui.Context, p *theme.Palette, card *karasOUINode, st *karasOUIState, blockLine int) {
	title, _ := card.Args[0].(string)
	var children []any
	if len(card.Args) >= 2 {
		children, _ = card.Args[1].([]any)
	}

	onSubmit := func(form *string, label string, values map[string]any) {
		fk := ""
		if form != nil {
			fk = *form
		}
		if st.submitted[fk] || st.submitting[fk] {
			return
		}
		sel := a.hdcSelection()
		if sel == nil || sel.Backend == nil || sel.Pane.ID == "" {
			return
		}
		payloadObj := karasOpenUISubmitInfo{
			Type:      "openui.submit",
			MessageID: fmt.Sprintf("openui-%d", blockLine),
			BlockLine: blockLine,
			Form:      form,
			Label:     label,
			Values:    values,
		}
		raw, err := json.Marshal(payloadObj)
		if err != nil {
			return
		}
		payload := "OpenUI " + string(raw)
		st.submitting[fk] = true
		paneID := sel.Pane.ID
		backend := sel.Backend
		go func() {
			ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
			defer cancel()
			err := backend.Prompt(ctx, paneID, payload)
			a.update(func() {
				st.submitting[fk] = false
				if err != nil {
					a.showToast(err.Error())
				} else {
					st.submitted[fk] = true
				}
			})
		}()
	}

	ui.Column(c.Key("karas-oui")).
		FillWidth().
		Padding(14, 16).
		Gap(10).
		Radius(radiusXl).
		Background(p.Card).
		Border(1, p.Border.Alpha(.7)).
		AlignItems(ui.Start).
		Children(func() {
			if title != "" {
				ui.Text(c.Key("t"), title).FontSize(13.5).FontWeight(600).TextColor(p.Foreground)
			}
			for i, raw := range children {
				if child, ok := raw.(*karasOUINode); ok {
					karasRenderOUIChild(c.Key(fmt.Sprintf("c-%d", i)), p, child, st, onSubmit)
				}
			}
		})
}

func karasRenderOUIChild(c *ui.Context, p *theme.Palette, n *karasOUINode, st *karasOUIState, onSubmit func(*string, string, map[string]any)) {
	switch n.Kind {
	case "Text":
		if len(n.Args) >= 1 {
			if s, ok := n.Args[0].(string); ok {
				ui.Text(c, s).FontSize(13.5).LineHeight(1.6).TextColor(p.Foreground.Alpha(.88)).Wrap()
			}
		}
	case "Badge":
		if len(n.Args) >= 1 {
			lbl, _ := n.Args[0].(string)
			tone := "neutral"
			if len(n.Args) >= 2 {
				if t, ok := n.Args[1].(string); ok {
					tone = t
				}
			}
			bg, fg := p.Muted, p.MutedForeground
			switch tone {
			case "success":
				bg, fg = msgGreen(p).Alpha(.16), msgGreen(p)
			case "warning":
				bg, fg = ui.Hex("#d9a05b").Alpha(.18), ui.Hex("#d9a05b")
			case "error":
				bg, fg = msgRed(p).Alpha(.16), msgRed(p)
			}
			// Fit-content pill (AlignSelf Start so it never stretches to 100% width!)
			ui.Row(c).AlignItems(ui.Center).Children(func() {
				ui.Box(c.Key("pill")).Padding(2.5, 8).Radius(999).Background(bg).Children(func() {
					ui.Text(c, lbl).FontSize(11.5).FontWeight(500).TextColor(fg)
				})
			})
		}
	case "KPI":
		if len(n.Args) >= 2 {
			lbl, _ := n.Args[0].(string)
			val, _ := n.Args[1].(string)
			delta := ""
			if len(n.Args) >= 3 {
				delta, _ = n.Args[2].(string)
			}
			ui.Column(c).FillWidth().Padding(10, 12).Gap(2).Radius(8).Background(p.CodeBlockBg).Border(1, p.CodeBlockEdge).Children(func() {
				ui.Text(c.Key("l"), lbl).FontSize(11.5).TextColor(p.MutedForeground)
				ui.Text(c.Key("v"), val).FontSize(16).FontWeight(600).TextColor(p.Foreground)
				if delta != "" {
					ui.Text(c.Key("d"), delta).FontSize(11.5).TextColor(p.MutedForeground)
				}
			})
		}
	case "Grid":
		if len(n.Args) >= 2 {
			items, _ := n.Args[1].([]any)
			ui.Row(c).FillWidth().Gap(10).Wrap().Children(func() {
				for i, raw := range items {
					if child, ok := raw.(*karasOUINode); ok {
						ui.Box(c.Key(fmt.Sprintf("g-%d", i))).Grow(1).MinWidth(140).Children(func() {
							karasRenderOUIChild(c.Key("in"), p, child, st, onSubmit)
						})
					}
				}
			})
		}
	case "Table":
		if len(n.Args) >= 2 {
			cols, _ := n.Args[0].([]any)
			rows, _ := n.Args[1].([]any)
			ui.Column(c).FillWidth().Radius(8).Border(1, p.Border.Alpha(.6)).Clip().Children(func() {
				ui.Row(c.Key("hdr")).FillWidth().Background(p.CodeBlockBg).Padding(7, 10).Gap(10).Children(func() {
					for i, col := range cols {
						ui.Text(c.Key(fmt.Sprintf("h-%d", i)), fmt.Sprint(col)).Grow(1).FontSize(12).FontWeight(500).TextColor(p.MutedForeground)
					}
				})
				for ri, rr := range rows {
					cells, _ := rr.([]any)
					ui.Row(c.Key(fmt.Sprintf("r-%d", ri))).FillWidth().Padding(7, 10).Gap(10).BorderWidth(1, 0, 0, 0).BorderColor(p.Border.Alpha(.45)).Children(func() {
						for ci, val := range cells {
							ui.Text(c.Key(fmt.Sprintf("c-%d", ci)), fmt.Sprint(val)).Grow(1).FontSize(12.5).TextColor(p.Foreground.Alpha(.9)).Wrap()
						}
					})
				}
			})
		}
	case "BarChart", "LineChart":
		if len(n.Args) >= 3 {
			title, _ := n.Args[0].(string)
			labels, _ := n.Args[1].([]any)
			values, _ := n.Args[2].([]any)
			maxV := 0.0
			for _, rv := range values {
				if f, ok := rv.(float64); ok && math.Abs(f) > maxV {
					maxV = math.Abs(f)
				}
			}
			if maxV == 0 {
				maxV = 1
			}
			ui.Column(c).FillWidth().Padding(10, 12).Gap(6).Radius(8).Background(p.CodeBlockBg).Border(1, p.CodeBlockEdge).Children(func() {
				ui.Text(c.Key("ct"), title).FontSize(12.5).FontWeight(500).TextColor(p.Foreground)
				for i := 0; i < len(labels) && i < len(values); i++ {
					f, _ := values[i].(float64)
					frac := float32(math.Max(0.04, math.Abs(f)/maxV))
					ui.Row(c.Key(fmt.Sprintf("b-%d", i))).FillWidth().Gap(8).AlignItems(ui.Center).Children(func() {
						ui.Text(c.Key("l"), fmt.Sprint(labels[i])).Width(92).FontSize(12).TextColor(p.MutedForeground).MaxLines(1)
						ui.Box(c.Key("tr")).Grow(1).Height(8).Radius(4).Background(p.Muted).Children(func() {
							ui.Box(c.Key("fl")).Width(frac * 220).Height(8).Radius(4).Background(p.Primary)
						})
						ui.Text(c.Key("v"), strconv.FormatFloat(f, 'f', -1, 64)).FontSize(12).TextColor(p.Foreground)
					})
				}
			})
		}
	case "Steps":
		if len(n.Args) >= 2 {
			items, _ := n.Args[0].([]any)
			curF, _ := n.Args[1].(float64)
			cur := int(curF)
			ui.Column(c).FillWidth().Gap(6).Children(func() {
				for i, raw := range items {
					sn := i + 1
					bg, fg := p.Muted, p.MutedForeground
					if sn < cur {
						bg, fg = msgGreen(p).Alpha(.2), msgGreen(p)
					} else if sn == cur {
						bg, fg = p.Primary, p.PrimaryForeground
					}
					ui.Row(c.Key(fmt.Sprintf("s-%d", i))).Gap(8).AlignItems(ui.Center).Children(func() {
						ui.Box(c.Key("n")).Size(20, 20).Radius(10).Background(bg).Justify(ui.Center).AlignItems(ui.Center).Children(func() {
							ui.Text(c, strconv.Itoa(sn)).FontSize(11).FontWeight(600).TextColor(fg)
						})
						ui.Text(c.Key("t"), fmt.Sprint(raw)).FontSize(13).TextColor(p.Foreground)
					})
				}
			})
		}
	case "Timeline":
		if len(n.Args) >= 1 {
			items, _ := n.Args[0].([]any)
			ui.Column(c).FillWidth().Gap(6).Children(func() {
				for i, raw := range items {
					pair, _ := raw.([]any)
					if len(pair) < 2 {
						continue
					}
					ui.Row(c.Key(fmt.Sprintf("tl-%d", i))).Gap(10).AlignItems(ui.Baseline).Children(func() {
						ui.Text(c.Key("k"), fmt.Sprint(pair[0])).Width(88).FontSize(12).TextColor(p.MutedForeground)
						ui.Text(c.Key("v"), fmt.Sprint(pair[1])).Grow(1).FontSize(13).TextColor(p.Foreground).Wrap()
					})
				}
			})
		}
	case "Tabs":
		if len(n.Args) >= 1 {
			rawTabs, _ := n.Args[0].([]any)
			var tabs []*karasOUINode
			for _, rt := range rawTabs {
				if tn, ok := rt.(*karasOUINode); ok && tn.Kind == "Tab" && len(tn.Args) >= 2 {
					tabs = append(tabs, tn)
				}
			}
			if len(tabs) > 0 {
				active := st.tabs["tabs"]
				if active < 0 || active >= len(tabs) {
					active = 0
				}
				ui.Column(c).FillWidth().Gap(8).Children(func() {
					ui.Row(c.Key("bar")).Gap(4).Children(func() {
						for i, tn := range tabs {
							lbl, _ := tn.Args[0].(string)
							bg, fg := ui.Transparent, p.MutedForeground
							if i == active {
								bg, fg = p.Sel, p.Foreground
							}
							b := ui.ButtonBase(c.Key(fmt.Sprintf("t-%d", i))).Padding(4, 10).Radius(6).Background(bg).Cursor(ui.CursorPointer)
							b.Children(func() { ui.Text(c, lbl).FontSize(12.5).FontWeight(500).TextColor(fg) })
							if b.Clicked() {
								st.tabs["tabs"] = i
								active = i
							}
						}
					})
					children, _ := tabs[active].Args[1].([]any)
					for i, raw := range children {
						if ch, ok := raw.(*karasOUINode); ok {
							karasRenderOUIChild(c.Key(fmt.Sprintf("p-%d-%d", active, i)), p, ch, st, onSubmit)
						}
					}
				})
			}
		}
	case "Button":
		if len(n.Args) >= 1 {
			lbl, _ := n.Args[0].(string)
			done := st.submitted[""]
			busy := st.submitting[""]
			ui.Row(c).Gap(8).AlignItems(ui.Center).Children(func() {
				b := ui.ButtonBase(c.Key("btn")).Padding(6, 14).Radius(radiusMd).Background(p.Primary).Disabled(done || busy).Cursor(ui.CursorPointer)
				b.Children(func() { ui.Text(c, lbl).FontSize(12.5).FontWeight(500).TextColor(p.PrimaryForeground) })
				if b.Clicked() && onSubmit != nil {
					onSubmit(nil, lbl, map[string]any{})
				}
				if done {
					ui.Text(c.Key("ok"), "✓").FontSize(12).TextColor(msgGreen(p))
				}
			})
		}
	case "Form":
		if len(n.Args) >= 3 {
			karasRenderOUIForm(c, p, n, st, onSubmit)
		}
	}
}

func karasRenderOUIForm(c *ui.Context, p *theme.Palette, n *karasOUINode, st *karasOUIState, onSubmit func(*string, string, map[string]any)) {
	formName, _ := n.Args[0].(string)
	fields, _ := n.Args[1].([]any)
	submitLabel, _ := n.Args[2].(string)
	if st.vals[formName] == nil {
		st.vals[formName] = map[string]any{}
	}
	if st.errs[formName] == nil {
		st.errs[formName] = map[string]string{}
	}
	vals := st.vals[formName]
	errs := st.errs[formName]
	done := st.submitted[formName]
	busy := st.submitting[formName]
	disabled := done || busy

	type fspec struct {
		name, kind string
		required   bool
		opts       []string
	}
	var specs []fspec

	ui.Column(c).FillWidth().Gap(10).Padding(2, 0).Children(func() {
		for i, raw := range fields {
			fn, ok := raw.(*karasOUINode)
			if !ok || len(fn.Args) < 2 {
				continue
			}
			fname, _ := fn.Args[0].(string)
			flabel, _ := fn.Args[1].(string)
			sp := fspec{name: fname, kind: fn.Kind}
			switch fn.Kind {
			case "Choice", "Select":
				if len(fn.Args) >= 3 {
					if opts, ok := fn.Args[2].([]any); ok {
						for _, o := range opts {
							if s, ok := o.(string); ok {
								sp.opts = append(sp.opts, s)
							}
						}
					}
				}
				if len(fn.Args) >= 4 {
					sp.required, _ = fn.Args[3].(bool)
				}
			default:
				if len(fn.Args) >= 3 {
					sp.required, _ = fn.Args[2].(bool)
				}
			}
			specs = append(specs, sp)

			fc := c.Key(fmt.Sprintf("f-%d-%s", i, fname))
			ui.Column(fc).FillWidth().Gap(4).Children(func() {
				capTxt := flabel
				if sp.required {
					capTxt += " *"
				}
				switch fn.Kind {
				case "Input":
					ui.Text(fc.Key("l"), capTxt).FontSize(12.5).FontWeight(500).TextColor(p.Foreground)
					cur, _ := vals[fname].(string)
					if ui.TextInput(fc.Key("in"), &cur).Disabled(disabled).FillWidth().Changed() {
						vals[fname] = cur
						delete(errs, fname)
					}
				case "Checkbox":
					cur, _ := vals[fname].(bool)
					if ui.Checkbox(fc.Key("cb"), &cur, capTxt).Disabled(disabled).Changed() {
						vals[fname] = cur
						delete(errs, fname)
					}
				case "Choice", "Select":
					ui.Text(fc.Key("l"), capTxt).FontSize(12.5).FontWeight(500).TextColor(p.Foreground)
					cur, _ := vals[fname].(string)
					ui.Row(fc.Key("opts")).Gap(6).Wrap().Children(func() {
						for oi, opt := range sp.opts {
							sel := cur == opt
							bg, fg, bdr := p.CodeBlockBg, p.RowFg, p.Border
							if sel {
								bg, fg, bdr = p.Sel, p.Foreground, p.Primary
							}
							ob := ui.ButtonBase(fc.Key(fmt.Sprintf("o-%d", oi))).
								Padding(5, 11).Radius(radiusMd).Background(bg).Border(1, bdr).
								Disabled(disabled).Cursor(ui.CursorPointer)
							ob.Children(func() { ui.Text(fc, opt).FontSize(12.5).TextColor(fg) })
							if ob.Clicked() {
								vals[fname] = opt
								delete(errs, fname)
							}
						}
					})
				}
				if em := errs[fname]; em != "" {
					ui.Text(fc.Key("e"), em).FontSize(11.5).TextColor(msgRed(p))
				}
			})
		}

		ui.Row(c.Key("acts")).Gap(8).AlignItems(ui.Center).Children(func() {
			b := ui.ButtonBase(c.Key("sub")).Padding(6, 14).Radius(radiusMd).Background(p.Primary).Disabled(disabled).Cursor(ui.CursorPointer)
			b.Children(func() { ui.Text(c, submitLabel).FontSize(12.5).FontWeight(500).TextColor(p.PrimaryForeground) })
			if b.Clicked() {
				ok := true
				out := make(map[string]any, len(specs))
				for _, sp := range specs {
					v := vals[sp.name]
					if sp.kind == "Checkbox" {
						bv, _ := v.(bool)
						if sp.required && !bv {
							errs[sp.name] = "*"
							ok = false
						}
						out[sp.name] = bv
					} else {
						sv, _ := v.(string)
						if sp.required && strings.TrimSpace(sv) == "" {
							errs[sp.name] = "*"
							ok = false
						}
						out[sp.name] = sv
					}
				}
				if ok && onSubmit != nil {
					fnCopy := formName
					onSubmit(&fnCopy, submitLabel, out)
				}
			}
			if done {
				ui.Text(c.Key("ok"), "✓").FontSize(12.5).TextColor(msgGreen(p))
			}
		})
	})
}
