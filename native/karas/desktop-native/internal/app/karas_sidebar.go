package app

import (
	"bytes"
	"crypto/rand"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"image"
	_ "image/gif"
	_ "image/jpeg"
	"image/png"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/egoist/mygo"
	"github.com/egoist/mygo/ui"
	xdraw "golang.org/x/image/draw"
	_ "golang.org/x/image/webp"

	"github.com/yetone/alma/desktop-native/internal/herdr"
	"github.com/yetone/alma/desktop-native/internal/i18n"
	"github.com/yetone/alma/desktop-native/internal/theme"
)

// Karas Bots & Chats sidebar sections + Bot creator/editor modal with preset
// avatars, local image upload, and direct 1-click chat launch.

type karasBot struct {
	ID         string `json:"id"`
	Name       string `json:"name"`
	BasePrompt string `json:"basePrompt,omitempty"`
	Mascot     string `json:"mascot,omitempty"`
	Avatar     string `json:"avatar,omitempty"`
	Color      string `json:"color,omitempty"`
	Image      string `json:"image,omitempty"`
}

type karasProfileSession struct {
	ID         string `json:"id"`
	Title      string `json:"title"`
	Workspace  string `json:"workspace"`
	Owner      string `json:"owner"`
	Home       bool   `json:"home"`
	Agent      string `json:"agent"`
	Model      string `json:"model"`
	Effort     string `json:"effort"`
	BasePrompt string `json:"basePrompt"`
	Archived   bool   `json:"archived"`
	DockOf     string `json:"dockOf,omitempty"`
	Address    string `json:"address"`
	Created    int64  `json:"created"`
	Source     string `json:"source,omitempty"`
	LocalOnly  bool   `json:"localOnly"`
}

type karasWorkspaceFile struct {
	ID         string                `json:"id"`
	Workspaces []map[string]any      `json:"workspaces"`
	Bots       []karasBot            `json:"bots"`
	Sessions   []karasProfileSession `json:"sessions"`
}

type karasSidebarState struct {
	loaded     bool
	modTime    time.Time
	file       karasWorkspaceFile
	foldedBots bool
	foldedBot  map[string]bool
	avatars    map[string]*ui.Bitmap
	starting   map[string]bool

	// Bot create/edit modal
	dialogOpen  bool
	dialogPres  presence
	editingID   string
	draftName   string
	draftPrompt string
	draftColor  string
	draftMascot string
	draftImage  string
	draftPreview *ui.Bitmap
	dialogErr   string
}

var (
	karasSideMu     sync.Mutex
	karasSideStates = map[*App]*karasSidebarState{}
)

var karasBotColors = []string{
	"#6aa6ff", "#58c98a", "#e5b567", "#f07178", "#c792ea", "#7fdbca", "#6b7280",
}

var karasBotPresets = []struct {
	ID    string
	Glyph string
	Color string
}{
	{"bot", "🤖", "#3b4252"},
	{"spark", "✨", "#4c3b6b"},
	{"bolt", "⚡", "#6b542b"},
	{"brain", "🧠", "#2b5b5e"},
	{"fox", "🦊", "#6e422c"},
	{"cat", "🐱", "#52445e"},
	{"octo", "🐙", "#3d4c6e"},
	{"target", "🎯", "#633842"},
}

func karasConfigDir() string {
	if d := os.Getenv("KARAS_CONFIG_HOME"); d != "" {
		return d
	}
	home, err := os.UserHomeDir()
	if err != nil {
		return ".karas"
	}
	base := os.Getenv("XDG_CONFIG_HOME")
	if base == "" {
		base = filepath.Join(home, ".config")
	}
	return filepath.Join(base, "karas")
}

func (a *App) karasSide() *karasSidebarState {
	karasSideMu.Lock()
	defer karasSideMu.Unlock()
	st := karasSideStates[a]
	if st == nil {
		st = &karasSidebarState{
			foldedBot: map[string]bool{},
			avatars:   map[string]*ui.Bitmap{},
			starting:  map[string]bool{},
		}
		karasSideStates[a] = st
	}
	return st
}

func (st *karasSidebarState) ensureLoaded() {
	path := filepath.Join(karasConfigDir(), "workspace.json")
	info, err := os.Stat(path)
	if err != nil {
		st.loaded = true
		return
	}
	if st.loaded && !info.ModTime().After(st.modTime) {
		return
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		return
	}
	var wf karasWorkspaceFile
	if json.Unmarshal(raw, &wf) != nil {
		return
	}
	st.file = wf
	st.modTime = info.ModTime()
	st.loaded = true
	st.rebuildAvatars()
}

func (st *karasSidebarState) rebuildAvatars() {
	clear(st.avatars)
	for _, b := range st.file.Bots {
		if bm := decodeDataURLBitmap(b.Image); bm != nil {
			st.avatars[b.ID] = bm
		}
	}
}

func (st *karasSidebarState) save() error {
	dir := karasConfigDir()
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return err
	}
	if st.file.ID == "" {
		st.file.ID = karasUUID()
	}
	data, err := json.MarshalIndent(st.file, "", "  ")
	if err != nil {
		return err
	}
	path := filepath.Join(dir, "workspace.json")
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, data, 0o600); err != nil {
		return err
	}
	if err := os.Rename(tmp, path); err != nil {
		_ = os.Remove(tmp)
		return err
	}
	if info, err := os.Stat(path); err == nil {
		st.modTime = info.ModTime()
	}
	st.rebuildAvatars()
	return nil
}

func decodeDataURLBitmap(u string) *ui.Bitmap {
	if !strings.HasPrefix(u, "data:image/") {
		return nil
	}
	_, b64, ok := strings.Cut(u, ";base64,")
	if !ok {
		return nil
	}
	raw, err := base64.StdEncoding.DecodeString(b64)
	if err != nil {
		return nil
	}
	bm, err := ui.DecodeBitmap(raw)
	if err != nil {
		return nil
	}
	bm.ReleasePixelsOnUpload()
	return bm
}

// encodeAvatarFile reads a local image, center-crops to square, scales to
// 192x192 PNG, and returns a data URL + decoded GPU bitmap for instant preview.
func encodeAvatarFile(path string) (string, *ui.Bitmap, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return "", nil, err
	}
	src, _, err := image.Decode(bytes.NewReader(raw))
	if err != nil {
		return "", nil, err
	}
	b := src.Bounds()
	side := min(b.Dx(), b.Dy())
	ox := b.Min.X + (b.Dx()-side)/2
	oy := b.Min.Y + (b.Dy()-side)/2
	crop := image.Rect(ox, oy, ox+side, oy+side)
	dst := image.NewRGBA(image.Rect(0, 0, 192, 192))
	xdraw.CatmullRom.Scale(dst, dst.Bounds(), src, crop, xdraw.Over, nil)
	var buf bytes.Buffer
	if err := png.Encode(&buf, dst); err != nil {
		return "", nil, err
	}
	dataURL := "data:image/png;base64," + base64.StdEncoding.EncodeToString(buf.Bytes())
	bm, err := ui.DecodeBitmap(buf.Bytes())
	if err != nil {
		return dataURL, nil, nil
	}
	bm.ReleasePixelsOnUpload()
	return dataURL, bm, nil
}

func karasUUID() string {
	var b [16]byte
	_, _ = rand.Read(b[:])
	return hex.EncodeToString(b[:4]) + "-" + hex.EncodeToString(b[4:6]) + "-" +
		hex.EncodeToString(b[6:8]) + "-" + hex.EncodeToString(b[8:10]) + "-" + hex.EncodeToString(b[10:])
}

func karasTr(en, zh string) string {
	if strings.HasPrefix(strings.ToLower(i18n.Language()), "zh") {
		return zh
	}
	return en
}

// karasPickBotAgent selects the preferred installed agent (omp first, then pi/claude/codex).
func karasPickBotAgent(installed []herdr.AgentKind) herdr.AgentKind {
	for _, want := range []herdr.AgentKind{"omp", "pi", "claude", "codex", "opencode"} {
		for _, k := range installed {
			if k == want {
				return want
			}
		}
	}
	return "omp"
}

// karasLaunchBotChat starts a live Herdr Core agent pane for bot, binds it to
// bot.ID in workspace.json, and opens that conversation immediately for chatting.
func (a *App) karasLaunchBotChat(sel hdsSel, bot karasBot, home bool) {
	st := a.karasSide()
	if sel.Store == nil || sel.Host == nil || !sel.State.HerdrOnline {
		a.showToast(karasTr("Herdr is not connected yet", "Herdr 尚未连接"))
		return
	}
	if st.starting[bot.ID] {
		return
	}
	snap := sel.State.Snapshot
	var ws herdr.Workspace
	if p := a.hdsProjectOf(sel); p != nil {
		ws = *p
	} else if len(snap.Workspaces) > 0 {
		ws = snap.Workspaces[0]
	} else {
		a.showToast(karasTr("Create a workspace first", "请先创建一个工作区"))
		return
	}
	cwd := snap.WorkspaceFolder(ws)
	agent := karasPickBotAgent(sel.State.Installed)
	permMode := hdsSavedPermMode(agent)
	hostID := sel.Host.ID
	store := sel.Store
	st.starting[bot.ID] = true

	go func() {
		paneID, err := store.NewAgentTabWithPerm(a.ctx, ws, cwd, agent, false, permMode)
		a.update(func() {
			delete(st.starting, bot.ID)
			if err != nil {
				a.pushToast(toastError, karasTr("Couldn't start bot session: ", "无法启动 Bot 会话：")+err.Error(), "")
				return
			}
			addr := strings.TrimPrefix(paneID, "hc:")
			st.file.Sessions = append(st.file.Sessions, karasProfileSession{
				ID:         karasUUID(),
				Title:      bot.Name,
				Workspace:  ws.Label,
				Owner:      bot.ID,
				Home:       home,
				Agent:      string(agent),
				BasePrompt: bot.BasePrompt,
				Address:    addr,
				Created:    time.Now().UnixMilli(),
				LocalOnly:  true,
			})
			_ = st.save()
			a.hdsOpenNewPane(hostID, paneID)
		})
	}()
}

// karasBotsSection renders the Karas "Bots" collapsible section directly inside
// the native sidebar. Clicking a Bot opens or launches a real live chat with it;
// hover actions provide "+" (new worker session) and pencil (edit Bot & avatar).
func (a *App) karasBotsSection(c *ui.Context, p *theme.Palette, sel hdsSel) {
	st := a.karasSide()
	st.ensureLoaded()

	type botPaneBinding struct {
		owner   string
		home    bool
		created int64
	}
	bindByPane := map[string]botPaneBinding{}
	for _, s := range st.file.Sessions {
		if s.Owner != "" && s.Address != "" {
			b := botPaneBinding{owner: s.Owner, home: s.Home, created: s.Created}
			for _, k := range []string{"hc:" + s.Address, s.Address} {
				if prev, ok := bindByPane[k]; !ok || b.created >= prev.created {
					bindByPane[k] = b
				}
			}
		}
	}
	homeByBot := map[string]herdr.Pane{}
	homeCreated := map[string]int64{}
	workersByBot := map[string][]herdr.Pane{}
	for _, pn := range sel.State.Snapshot.Panes {
		b, ok := bindByPane[pn.ID]
		if !ok {
			continue
		}
		if b.home {
			if _, has := homeByBot[b.owner]; !has || b.created >= homeCreated[b.owner] {
				homeByBot[b.owner] = pn
				homeCreated[b.owner] = b.created
			}
		} else {
			workersByBot[b.owner] = append(workersByBot[b.owner], pn)
		}
	}
	ui.Column(c.Key("karas-bots")).FillWidth().Margin(2, 0, 6, 0).Gap(1).Children(func() {
		ui.Row(c.Key("hdr")).FillWidth().Height(24).Padding(0, 4, 0, 6).AlignItems(ui.Center).Children(func() {
			hb := ui.ButtonBase(c.Key("fold")).Gap(4).AlignItems(ui.Center).Padding(2, 2).Radius(5).Label("Bots")
			fg := p.MutedForeground
			if hb.Hovered() {
				fg = p.Foreground
			}
			hb.Children(func() {
				ui.Text(c, "Bots").FontSize(11.5).FontWeight(500).TextColor(fg)
				chev := hdsIChevronDown
				if st.foldedBots {
					chev = hdcs2ChevronRight
				}
				ui.Icon(c, chev).Size(10, 10).TextColor(p.MutedForeground.Alpha(.7))
			})
			if hb.Clicked() {
				st.foldedBots = !st.foldedBots
			}
			ui.Box(c).Grow(1)
			addBtn := a.hdsIconButton(c, p, "karas-bot-add", hdsIPlus, karasTr("New bot", "新建 Bot"), false, false, false)
			if addBtn.Clicked() {
				st.openBotDialog(nil)
			}
		})

		hdsReveal(c, "karas-bots-body", !st.foldedBots, func(ui.Element) {
			ui.Column(c.Key("list")).FillWidth().Gap(1).Children(func() {
				if len(st.file.Bots) == 0 {
					nb := ui.ButtonBase(c.Key("empty-new-bot")).FillWidth().Height(28).Radius(7).Padding(0, 8).Gap(6).AlignItems(ui.Center).
						Label(karasTr("New bot", "新建 Bot"))
					if nb.Hovered() {
						nb.Background(hdsPick(sbHoverFill(p), p.Foreground.Alpha(0.04)))
					}
					nb.Transition(colorFade(hoverDuration))
					nb.Children(func() {
						ui.Icon(c, hdsIPlus).Size(13, 13).TextColor(p.MutedForeground)
						ui.Text(c, karasTr("New bot", "新建 Bot")).FontSize(12.5).TextColor(p.MutedForeground)
					})
					if nb.Clicked() {
						st.openBotDialog(nil)
					}
					return
				}

				activePane := hdsActivePane(sel, a.cvRoute())
				for i := range st.file.Bots {
					bot := st.file.Bots[i]
					homePane, hasHome := homeByBot[bot.ID]
					workers := workersByBot[bot.ID]
					folded := st.foldedBot[bot.ID]
					bc := c.Key("bot-" + bot.ID)

					row := ui.Row(bc.Key("row")).FillWidth().Height(30).Radius(7).Padding(0, 6).Gap(4).AlignItems(ui.Center)
					hov := row.Hovered()
					isActive := hasHome && homePane.ID == activePane
					if isActive {
						row.Background(p.Sel)
					} else if hov {
						row.Background(hdsPick(sbHoverFill(p), p.Foreground.Alpha(0.04)))
					}
					row.Transition(colorFade(hoverDuration))

					row.Children(func() {
						// Clicking the Bot directly opens its main (home) session, or launches one if none is live.
						btn := ui.ButtonBase(bc.Key("open")).Grow(1).MinWidth(0).Height(30).Gap(7).AlignItems(ui.Center).Label(bot.Name)
						btn.Children(func() {
							st.botAvatar(bc.Key("av"), p, bot, 18)
							ui.Text(bc.Key("nm"), bot.Name).Grow(1).MinWidth(0).FontSize(13).FontWeight(500).
								TextColor(p.Foreground).SingleLine().Ellipsis("…").TextAlign(ui.Start)
						})
						if btn.Clicked() {
							if hasHome {
								a.navigate(herdr.PaneRoute(herdr.LocalHostID, homePane.ID))
							} else {
								a.karasLaunchBotChat(sel, bot, true)
							}
						}

						if st.starting[bot.ID] || (hasHome && homePane.AgentStatus == "working" && !hov) {
							hdsSpin(ui.Icon(bc, hdsILoader2).Size(11, 11).TextColor(p.MutedForeground))
						} else if hov {
							newW := a.hdsIconButton(bc, p, "neww", hdsIPlus, karasTr("New worker · ", "新建 Worker · ")+bot.Name, false, false, false)
							if newW.Clicked() {
								a.karasLaunchBotChat(sel, bot, false)
							}
							editB := a.hdsIconButton(bc, p, "edit", hdsIPencil, karasTr("Edit bot", "编辑 Bot"), false, false, false)
							if editB.Clicked() {
								st.openBotDialog(&bot)
							}
						} else if len(workers) > 0 {
							ui.Text(bc.Key("cnt"), strconv.Itoa(len(workers))).FontSize(11).TextColor(p.MutedForeground).Shrink(0)
						}
						if len(workers) > 0 {
							fb := ui.ButtonBase(bc.Key("fold")).Size(20, 20).Radius(5).Justify(ui.Center).AlignItems(ui.Center).Label(bot.Name)
							chev := hdsIChevronDown
							if folded {
								chev = hdcs2ChevronRight
							}
							fb.Children(func() { ui.Icon(bc, chev).Size(10, 10).TextColor(p.MutedForeground) })
							if fb.Clicked() {
								st.foldedBot[bot.ID] = !folded
							}
						}
					})

					if len(workers) > 0 && !folded {
						ui.Column(bc.Key("kids")).FillWidth().Padding(1, 0, 2, 16).Gap(1).Children(func() {
							for _, pn := range workers {
								pane := pn
								active := pane.ID == activePane
								kb := ui.ButtonBase(bc.Key("p-"+pane.ID)).FillWidth().Height(27).Radius(6).Padding(0, 8).Gap(6).AlignItems(ui.Center).Label(pane.Title)
								if active {
									kb.Background(p.Sel)
								} else if kb.Hovered() {
									kb.Background(hdsPick(sbHoverFill(p), p.Foreground.Alpha(0.04)))
								}
								kb.Transition(colorFade(hoverDuration))
								fg := p.RowFg
								if active {
									fg = p.Foreground
								}
								kb.Children(func() {
									agent := pane.Agent
									if agent == "" {
										agent = pane.SessionAgent
									}
									if agent != "" {
										hdsAgentMark(bc.Key("mk-"+pane.ID), p, agent, true, !active)
									}
									title := strings.TrimSpace(pane.TurnTitle)
									if title == "" {
										title = strings.TrimSpace(pane.Title)
									}
									if title == "" {
										title = agent
									}
									ui.Text(bc, title).Grow(1).MinWidth(0).FontSize(12.5).TextColor(fg).SingleLine().Ellipsis("…").TextAlign(ui.Start)
									if pane.AgentStatus == "working" {
										hdsSpin(ui.Icon(bc.Key("sp-"+pane.ID), hdsILoader2).Size(10, 10).TextColor(p.MutedForeground))
									}
								})
								if kb.Clicked() {
									a.navigate(herdr.PaneRoute(herdr.LocalHostID, pane.ID))
								}
							}
						})
					}
				}
			})
		})
	})
}

// karasFilterUnassigned removes conversations already owned by a Karas Bot
// from the unassigned Chats list so they never appear twice in the sidebar.
func (a *App) karasFilterUnassigned(list []herdr.Conversation) []herdr.Conversation {
	st := a.karasSide()
	st.ensureLoaded()
	if len(st.file.Sessions) == 0 {
		return list
	}
	owned := map[string]bool{}
	for _, s := range st.file.Sessions {
		if s.Owner != "" && s.Address != "" {
			owned["hc:"+s.Address] = true
			owned[s.Address] = true
		}
	}
	if len(owned) == 0 {
		return list
	}
	out := make([]herdr.Conversation, 0, len(list))
	for _, cv := range list {
		if owned[cv.Pane.ID] {
			continue
		}
		out = append(out, cv)
	}
	return out
}

func (st *karasSidebarState) botAvatar(c *ui.Context, p *theme.Palette, b karasBot, sz float32) {
	if bm := st.avatars[b.ID]; bm != nil {
		ui.Image(c, bm).Size(sz, sz).Radius(sz / 2).Shrink(0)
		return
	}
	karasRenderGlyphAvatar(c, p, b.Name, b.Mascot, b.Color, sz)
}

func karasRenderGlyphAvatar(c *ui.Context, p *theme.Palette, name, mascot, hexColor string, sz float32) {
	bg := p.Muted
	glyph := ""
	for _, pr := range karasBotPresets {
		if pr.ID == mascot || pr.Glyph == mascot {
			glyph = pr.Glyph
			if hexColor == "" {
				hexColor = pr.Color
			}
			break
		}
	}
	if strings.HasPrefix(hexColor, "#") && len(hexColor) == 7 {
		bg = ui.Hex(hexColor)
	}
	if glyph == "" {
		glyph = "B"
		if r := []rune(strings.TrimSpace(name)); len(r) > 0 {
			glyph = strings.ToUpper(string(r[0]))
		}
	}
	ui.Box(c).Size(sz, sz).Radius(sz / 2).Background(bg).Justify(ui.Center).AlignItems(ui.Center).Shrink(0).Children(func() {
		ui.Text(c, glyph).FontSize(sz * 0.54).FontWeight(600).TextColor(p.Foreground)
	})
}

// karasChatsHeader renders the dedicated "Chats" / "对话" section divider above
// the conversation list so Bots and Chats sit as two distinct sidebar sections.
func (a *App) karasChatsHeader(c *ui.Context, p *theme.Palette, sel hdsSel) {
	ui.Row(c.Key("karas-chats-hdr")).FillWidth().Height(24).Margin(4, 0, 2, 0).Padding(0, 4, 0, 6).AlignItems(ui.Center).Children(func() {
		ui.Text(c, karasTr("Chats", "对话")).FontSize(11.5).FontWeight(500).TextColor(p.MutedForeground)
		ui.Box(c).Grow(1)
		if sel.Store != nil && sel.State.HerdrOnline {
			nb := a.hdsIconButton(c, p, "karas-new-chat", hdsIPlus, karasTr("New chat", "新建对话"), false, false, false)
			if nb.Clicked() {
				a.hdncNewChat()
			}
		}
	})
}

func (st *karasSidebarState) openBotDialog(existing *karasBot) {
	st.dialogOpen = true
	st.dialogErr = ""
	if existing != nil {
		st.editingID = existing.ID
		st.draftName = existing.Name
		st.draftPrompt = existing.BasePrompt
		st.draftColor = existing.Color
		st.draftMascot = existing.Mascot
		st.draftImage = existing.Image
		st.draftPreview = st.avatars[existing.ID]
		if st.draftPreview == nil && existing.Image != "" {
			st.draftPreview = decodeDataURLBitmap(existing.Image)
		}
		return
	}
	st.editingID = ""
	st.draftName = ""
	st.draftPrompt = ""
	st.draftColor = karasBotColors[len(st.file.Bots)%len(karasBotColors)]
	st.draftMascot = "bot"
	st.draftImage = ""
	st.draftPreview = nil
}

// karasBotDialogOverlay draws the native Create / Edit Bot modal dialog with
// live avatar preview, preset avatar picker, local image upload, and spring motion.
func (a *App) karasBotDialogOverlay(c *ui.Context, p *theme.Palette) {
	st := a.karasSide()
	if !st.dialogPres.shown(st.dialogOpen) {
		return
	}
	editing := st.editingID != ""
	title := karasTr("New Bot", "新建 Bot")
	if editing {
		title = karasTr("Edit Bot", "编辑 Bot")
	}

	backdrop := ui.Box(c.Key("karas-bot-dlg")).Absolute().Top(0).Right(0).Bottom(0).Left(0).
		Justify(ui.Center).AlignItems(ui.Center)
	bgOp := st.dialogPres.progress(backdrop, st.dialogOpen, dialogDuration, cssEaseOut)
	backdrop.Background(ui.RGBA(0, 0, 0, 0.48*bgOp))
	if !st.dialogOpen {
		backdrop.IgnoreInput(true)
	}
	backdrop.Children(func() {
		dismiss := ui.ButtonBase(c.Key("karas-bot-dismiss")).Absolute().Top(0).Right(0).Bottom(0).Left(0).Label(karasTr("Close", "关闭"))
		if dismiss.Clicked() && st.dialogOpen {
			st.dialogOpen = false
		}
		ui.Box(c.Key("karas-bot-stage")).
			Absolute().Top(0).Right(0).Bottom(0).Left(0).
			Justify(ui.Center).AlignItems(ui.Center).
			PassThrough().
			Children(func() {
				card := ui.Column(c.Key("card")).Width(494).MaxWidthPercent(92).Padding(20).Gap(14).
					Radius(14).Background(p.Popover).Border(1, p.Border).Shadow(0, 12, 36, 0, p.CardShadow)
				st.dialogPres.dialogPanel(card, st.dialogOpen)
				card.Children(func() {
					ui.Row(c.Key("top")).FillWidth().AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
						ui.Text(c, title).FontSize(15).FontWeight(600).TextColor(p.Foreground)
						if a.hdsIconButton(c, p, "close", hdciX, karasTr("Close", "关闭"), false, false, false).Clicked() {
							st.dialogOpen = false
						}
					})

					// Identity row: live 52px circular avatar preview + Name input
					ui.Row(c.Key("ident")).FillWidth().Gap(14).AlignItems(ui.Center).Children(func() {
						if st.draftPreview != nil {
							ui.Image(c.Key("prev-img"), st.draftPreview).Size(52, 52).Radius(26).Shrink(0)
						} else {
							karasRenderGlyphAvatar(c.Key("prev-gl"), p, st.draftName, st.draftMascot, st.draftColor, 52)
						}
						ui.Column(c.Key("name-f")).Grow(1).Gap(6).Children(func() {
							ui.Text(c, karasTr("Bot name", "Bot 名称")).FontSize(12.5).FontWeight(500).TextColor(p.Foreground)
							ui.TextInput(c.Key("name-in"), &st.draftName).Placeholder(karasTr("e.g. ATRI", "例如：ATRI")).FillWidth()
						})
					})

					// Avatar editor: Upload photo button + Preset avatars + Color swatches
					ui.Column(c.Key("av-sec")).FillWidth().Gap(8).Children(func() {
						ui.Row(c.Key("av-top")).FillWidth().AlignItems(ui.Center).Justify(ui.SpaceBetween).Children(func() {
							ui.Text(c, karasTr("Avatar", "头像")).FontSize(12.5).FontWeight(500).TextColor(p.Foreground)
							ui.Row(c.Key("av-btns")).Gap(6).AlignItems(ui.Center).Children(func() {
								if karasPillBtn(c.Key("upload"), p, karasTr("Upload photo…", "上传头像…"), false) && a.win != nil {
									win := a.win
									go func() {
										paths, err := mygo.Dialog.Open(mygo.OpenDialogOptions{
											Parent: win,
											Filters: []mygo.FileFilter{{
												Name:       "Images",
												Extensions: []string{"png", "jpg", "jpeg", "webp", "gif"},
											}},
										})
										if err != nil || len(paths) == 0 {
											return
										}
										dataURL, bm, encErr := encodeAvatarFile(paths[0])
										a.update(func() {
											if encErr != nil {
												st.dialogErr = karasTr("Invalid image: ", "无法读取图片：") + encErr.Error()
												return
											}
											st.dialogErr = ""
											st.draftImage = dataURL
											st.draftPreview = bm
										})
									}()
								}
								if st.draftImage != "" {
									if karasPillBtn(c.Key("clear-img"), p, karasTr("Remove", "移除图片"), false) {
										st.draftImage = ""
										st.draftPreview = nil
									}
								}
							})
						})

						// Preset icon avatars
						ui.Row(c.Key("presets")).Gap(6).Wrap().Children(func() {
							for _, pr := range karasBotPresets {
								preset := pr
								sel := st.draftImage == "" && st.draftMascot == preset.ID
								b := ui.ButtonBase(c.Key("pr-"+preset.ID)).Size(30, 30).Radius(15).
									Background(ui.Hex(preset.Color)).Justify(ui.Center).AlignItems(ui.Center).Label(preset.ID)
								if sel {
									b.Border(2, p.Foreground)
								}
								mgPress(b, .92, b.Pressed())
								b.Children(func() { ui.Text(c, preset.Glyph).FontSize(14) })
								if b.Clicked() {
									st.draftImage = ""
									st.draftPreview = nil
									st.draftMascot = preset.ID
									st.draftColor = preset.Color
								}
							}
						})

						// Color swatches (letter monogram avatar)
						ui.Row(c.Key("swatches")).Gap(7).AlignItems(ui.Center).Children(func() {
							for i, hexCol := range karasBotColors {
								col := hexCol
								sel := st.draftImage == "" && st.draftMascot == "letter" && st.draftColor == col
								sw := ui.ButtonBase(c.Key(strconv.Itoa(i))).Size(22, 22).Radius(11).Background(ui.Hex(col)).Label(col)
								if sel {
									sw.Border(2, p.Foreground)
								}
								mgPress(sw, .92, sw.Pressed())
								if sw.Clicked() {
									st.draftImage = ""
									st.draftPreview = nil
									st.draftMascot = "letter"
									st.draftColor = col
								}
							}
						})
					})

					ui.Column(c.Key("prompt-f")).FillWidth().Gap(6).Children(func() {
						ui.Text(c, karasTr("Base prompt (optional)", "基础提示词（可选）")).FontSize(12.5).FontWeight(500).TextColor(p.Foreground)
						ui.TextArea(c.Key("prompt-in"), &st.draftPrompt).Lines(3, 6).FillWidth().
							Placeholder(karasTr("Describe this bot's role and responsibilities…", "描述这个 Bot 的角色与职责…"))
					})

					if st.dialogErr != "" {
						ui.Text(c.Key("err"), st.dialogErr).FontSize(12).TextColor(p.Destructive)
					}

					ui.Row(c.Key("acts")).FillWidth().Gap(8).AlignItems(ui.Center).Children(func() {
						if editing {
							del := ui.ButtonBase(c.Key("del")).Padding(6, 12).Radius(radiusMd).Background(p.Destructive.Alpha(.14)).
								Label(karasTr("Delete", "删除"))
							mgPress(del, .96, del.Pressed())
							del.Children(func() { ui.Text(c, karasTr("Delete", "删除")).FontSize(12.5).FontWeight(500).TextColor(p.Destructive) })
							if del.Clicked() {
								next := make([]karasBot, 0, len(st.file.Bots))
								for _, b := range st.file.Bots {
									if b.ID != st.editingID {
										next = append(next, b)
									}
								}
								st.file.Bots = next
								_ = st.save()
								st.dialogOpen = false
							}
						}
						ui.Box(c).Grow(1)
						cancel := ui.ButtonBase(c.Key("cancel")).Padding(6, 14).Radius(radiusMd).Background(p.Muted).Label(karasTr("Cancel", "取消"))
						mgPress(cancel, .96, cancel.Pressed())
						cancel.Children(func() { ui.Text(c, karasTr("Cancel", "取消")).FontSize(12.5).TextColor(p.Foreground) })
						if cancel.Clicked() {
							st.dialogOpen = false
						}
						saveLbl := karasTr("Create Bot", "创建 Bot")
						if editing {
							saveLbl = karasTr("Save", "保存")
						}
						save := ui.ButtonBase(c.Key("save")).Padding(6, 14).Radius(radiusMd).Background(p.Primary).Label(saveLbl)
						mgPress(save, .96, save.Pressed())
						save.Children(func() { ui.Text(c, saveLbl).FontSize(12.5).FontWeight(500).TextColor(p.PrimaryForeground) })
						if save.Clicked() {
							name := strings.TrimSpace(st.draftName)
							if name == "" {
								st.dialogErr = karasTr("Please enter a bot name.", "请输入 Bot 名称。")
								return
							}
							if editing {
								for i := range st.file.Bots {
									if st.file.Bots[i].ID == st.editingID {
										st.file.Bots[i].Name = name
										st.file.Bots[i].BasePrompt = strings.TrimSpace(st.draftPrompt)
										st.file.Bots[i].Color = st.draftColor
										st.file.Bots[i].Mascot = st.draftMascot
										st.file.Bots[i].Image = st.draftImage
										break
									}
								}
							} else {
								st.file.Bots = append(st.file.Bots, karasBot{
									ID:         karasUUID(),
									Name:       name,
									BasePrompt: strings.TrimSpace(st.draftPrompt),
									Color:      st.draftColor,
									Mascot:     st.draftMascot,
									Image:      st.draftImage,
								})
							}
							if err := st.save(); err != nil {
								st.dialogErr = err.Error()
								return
							}
							st.dialogOpen = false
						}
					})
				})
			})
	})
}
