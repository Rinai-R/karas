package app

import (
	"context"
	"image"
	"sort"
	"strings"
	"sync"
	"time"
	"unicode"

	"github.com/egoist/mygo/ui"

	"github.com/yetone/alma/desktop-native/internal/herdr"
	"github.com/yetone/alma/desktop-native/internal/theme"
)

// Kitty Graphics Protocol Unicode placeholder character (U+10EEEE) and its
// official 297-entry row/column/MSB combining diacritic table.
const hdtKittyPlaceholder rune = 0x10EEEE

var hdtKittyDiacritics = [297]rune{
	0x0305, 0x030D, 0x030E, 0x0310, 0x0312, 0x033D, 0x033E, 0x033F, 0x0346, 0x034A, 0x034B, 0x034C,
	0x0350, 0x0351, 0x0352, 0x0357, 0x035B, 0x0363, 0x0364, 0x0365, 0x0366, 0x0367, 0x0368, 0x0369,
	0x036A, 0x036B, 0x036C, 0x036D, 0x036E, 0x036F, 0x0483, 0x0484, 0x0485, 0x0486, 0x0487, 0x0592,
	0x0593, 0x0594, 0x0595, 0x0597, 0x0598, 0x0599, 0x059C, 0x059D, 0x059E, 0x059F, 0x05A0, 0x05A1,
	0x05A8, 0x05A9, 0x05AB, 0x05AC, 0x05AF, 0x05C4, 0x0610, 0x0611, 0x0612, 0x0613, 0x0614, 0x0615,
	0x0616, 0x0617, 0x0657, 0x0658, 0x0659, 0x065A, 0x065B, 0x065D, 0x065E, 0x06D6, 0x06D7, 0x06D8,
	0x06D9, 0x06DA, 0x06DB, 0x06DC, 0x06DF, 0x06E0, 0x06E1, 0x06E2, 0x06E4, 0x06E7, 0x06E8, 0x06EB,
	0x06EC, 0x0730, 0x0732, 0x0733, 0x0735, 0x0736, 0x073A, 0x073D, 0x073F, 0x0740, 0x0741, 0x0743,
	0x0745, 0x0747, 0x0749, 0x074A, 0x07EB, 0x07EC, 0x07ED, 0x07EE, 0x07EF, 0x07F0, 0x07F1, 0x07F3,
	0x0816, 0x0817, 0x0818, 0x0819, 0x081B, 0x081C, 0x081D, 0x081E, 0x081F, 0x0820, 0x0821, 0x0822,
	0x0823, 0x0825, 0x0826, 0x0827, 0x0829, 0x082A, 0x082B, 0x082C, 0x082D, 0x0951, 0x0953, 0x0954,
	0x0F82, 0x0F83, 0x0F86, 0x0F87, 0x135D, 0x135E, 0x135F, 0x17DD, 0x193A, 0x1A17, 0x1A75, 0x1A76,
	0x1A77, 0x1A78, 0x1A79, 0x1A7A, 0x1A7B, 0x1A7C, 0x1B6B, 0x1B6D, 0x1B6E, 0x1B6F, 0x1B70, 0x1B71,
	0x1B72, 0x1B73, 0x1CD0, 0x1CD1, 0x1CD2, 0x1CDA, 0x1CDB, 0x1CE0, 0x1DC0, 0x1DC1, 0x1DC3, 0x1DC4,
	0x1DC5, 0x1DC6, 0x1DC7, 0x1DC8, 0x1DC9, 0x1DCB, 0x1DCC, 0x1DD1, 0x1DD2, 0x1DD3, 0x1DD4, 0x1DD5,
	0x1DD6, 0x1DD7, 0x1DD8, 0x1DD9, 0x1DDA, 0x1DDB, 0x1DDC, 0x1DDD, 0x1DDE, 0x1DDF, 0x1DE0, 0x1DE1,
	0x1DE2, 0x1DE3, 0x1DE4, 0x1DE5, 0x1DE6, 0x1DFE, 0x20D0, 0x20D1, 0x20D4, 0x20D5, 0x20D6, 0x20D7,
	0x20DB, 0x20DC, 0x20E1, 0x20E7, 0x20E9, 0x20F0, 0x2CEF, 0x2CF0, 0x2CF1, 0x2DE0, 0x2DE1, 0x2DE2,
	0x2DE3, 0x2DE4, 0x2DE5, 0x2DE6, 0x2DE7, 0x2DE8, 0x2DE9, 0x2DEA, 0x2DEB, 0x2DEC, 0x2DED, 0x2DEE,
	0x2DEF, 0x2DF0, 0x2DF1, 0x2DF2, 0x2DF3, 0x2DF4, 0x2DF5, 0x2DF6, 0x2DF7, 0x2DF8, 0x2DF9, 0x2DFA,
	0x2DFB, 0x2DFC, 0x2DFD, 0x2DFE, 0x2DFF, 0xA66F, 0xA67C, 0xA67D, 0xA6F0, 0xA6F1, 0xA8E0, 0xA8E1,
	0xA8E2, 0xA8E3, 0xA8E4, 0xA8E5, 0xA8E6, 0xA8E7, 0xA8E8, 0xA8E9, 0xA8EA, 0xA8EB, 0xA8EC, 0xA8ED,
	0xA8EE, 0xA8EF, 0xA8F0, 0xA8F1, 0xAAB0, 0xAAB2, 0xAAB3, 0xAAB7, 0xAAB8, 0xAABE, 0xAABF, 0xAAC1,
	0xFE20, 0xFE21, 0xFE22, 0xFE23, 0xFE24, 0xFE25, 0xFE26, 0x10A0F, 0x10A38, 0x1D185, 0x1D186, 0x1D187,
	0x1D188, 0x1D189, 0x1D1AA, 0x1D1AB, 0x1D1AC, 0x1D1AD, 0x1D242, 0x1D243, 0x1D244,
}

func hdtKittyDiacriticIndex(r rune) int {
	if r < hdtKittyDiacritics[0] || r > hdtKittyDiacritics[len(hdtKittyDiacritics)-1] {
		return -1
	}
	i := sort.Search(len(hdtKittyDiacritics), func(i int) bool { return hdtKittyDiacritics[i] >= r })
	if i < len(hdtKittyDiacritics) && hdtKittyDiacritics[i] == r {
		return i
	}
	return -1
}

// hdtKittyRun is a contiguous horizontal run of Kitty Unicode placeholder cells
// belonging to the same image ID and image row inside one terminal row.
type hdtKittyRun struct {
	id      uint32
	imgRow  int
	imgCol0 int
	count   int
	x       float32
	cellW   float32
}

// hdtStripKittySpan strips U+10EEEE + Kitty row/col/MSB combining diacritics from
// a terminal ANSI span, replacing each placeholder cell with a single space so
// text layout, cursor alignment, and selection stay exact while zero tofu boxes
// ever paint. Returns the decoded hdtKittyRun slices for GPU image blitting.
func hdtStripKittySpan(s herdr.AnsiSpan, startX, cellW float32) (cleaned string, runs []hdtKittyRun, hasKitty bool) {
	if !strings.ContainsRune(s.Text, hdtKittyPlaceholder) {
		return s.Text, nil, false
	}
	hasKitty = true
	baseID := uint32(0)
	if s.Style.Fg.Kind == herdr.ColorRGB {
		baseID = (uint32(s.Style.Fg.R) << 16) | (uint32(s.Style.Fg.G) << 8) | uint32(s.Style.Fg.B)
	}
	rs := []rune(s.Text)
	var out strings.Builder
	out.Grow(len(rs))
	curX := startX
	prevID := uint32(0)
	prevRow := -1
	prevCol := -1

	for i := 0; i < len(rs); {
		r := rs[i]
		if r != hdtKittyPlaceholder {
			out.WriteRune(r)
			if w := herdr.CellWidth(string(r)); w > 0 {
				curX += float32(w) * cellW
			}
			prevID, prevRow, prevCol = 0, -1, -1
			i++
			continue
		}
		i++
		// Consume up to 3 Kitty diacritics (row, col, MSB of image ID) plus any stray Mn marks.
		diac := [3]int{-1, -1, -1}
		dn := 0
		for i < len(rs) {
			if idx := hdtKittyDiacriticIndex(rs[i]); idx >= 0 {
				if dn < 3 {
					diac[dn] = idx
					dn++
				}
				i++
				continue
			}
			if unicode.Is(unicode.Mn, rs[i]) {
				i++
				continue
			}
			break
		}
		imgID := baseID
		if diac[2] >= 0 {
			imgID |= uint32(diac[2]) << 24
		} else if dn == 0 && prevID > 0 && (prevID&0xFFFFFF) == baseID {
			// Per Kitty spec: a bare U+10EEEE inherits the previous cell's full ID (including MSB), row, and col+1.
			imgID = prevID
		}
		imgRow := 0
		if diac[0] >= 0 {
			imgRow = diac[0]
		} else if prevRow >= 0 && imgID == prevID {
			imgRow = prevRow
		}
		imgCol := 0
		if diac[1] >= 0 {
			imgCol = diac[1]
		} else if prevCol >= 0 && imgID == prevID && imgRow == prevRow {
			imgCol = prevCol + 1
		}
		out.WriteByte(' ')
		if imgID > 0 {
			if n := len(runs); n > 0 &&
				runs[n-1].id == imgID &&
				runs[n-1].imgRow == imgRow &&
				runs[n-1].imgCol0+runs[n-1].count == imgCol {
				runs[n-1].count++
			} else {
				runs = append(runs, hdtKittyRun{
					id:      imgID,
					imgRow:  imgRow,
					imgCol0: imgCol,
					count:   1,
					x:       curX,
					cellW:   cellW,
				})
			}
		}
		prevID, prevRow, prevCol = imgID, imgRow, imgCol
		curX += cellW
	}
	return out.String(), runs, true
}

type hdtKittyCacheKey struct {
	hostID string
	paneID string
	imgID  uint32
}

type hdtKittyEntry struct {
	bm       *ui.Bitmap
	imgW     float32
	imgH     float32
	cols     int
	rows     int
	loading  bool
	failed   bool
	failedAt time.Time
	seq      uint64
}

var (
	hdtKittyMu    sync.Mutex
	hdtKittyCache = map[hdtKittyCacheKey]*hdtKittyEntry{}
	hdtKittySeq   uint64
)

const hdtKittyMaxBitmaps = 32

func hdtKittyLookup(hostID, paneID string, imgID uint32) (bm *ui.Bitmap, imgW, imgH float32, cols, rows int, needFetch bool) {
	k := hdtKittyCacheKey{hostID: hostID, paneID: paneID, imgID: imgID}
	hdtKittyMu.Lock()
	defer hdtKittyMu.Unlock()
	e := hdtKittyCache[k]
	if e == nil {
		hdtKittySeq++
		hdtKittyCache[k] = &hdtKittyEntry{loading: true, seq: hdtKittySeq}
		return nil, 0, 0, 0, 0, true
	}
	hdtKittySeq++
	e.seq = hdtKittySeq
	if e.bm != nil {
		return e.bm, e.imgW, e.imgH, e.cols, e.rows, false
	}
	if e.loading {
		return nil, 0, 0, 0, 0, false
	}
	if e.failed && time.Since(e.failedAt) < 15*time.Second {
		return nil, 0, 0, 0, 0, false
	}
	e.loading = true
	e.failed = false
	return nil, 0, 0, 0, 0, true
}

func hdtKittyStore(hostID, paneID string, imgID uint32, bm *ui.Bitmap, imgW, imgH float32, cols, rows int) {
	k := hdtKittyCacheKey{hostID: hostID, paneID: paneID, imgID: imgID}
	hdtKittyMu.Lock()
	defer hdtKittyMu.Unlock()
	hdtKittySeq++
	if bm == nil {
		hdtKittyCache[k] = &hdtKittyEntry{failed: true, failedAt: time.Now(), seq: hdtKittySeq}
		return
	}
	bm.ReleasePixelsOnUpload()
	hdtKittyCache[k] = &hdtKittyEntry{
		bm:   bm,
		imgW: imgW,
		imgH: imgH,
		cols: cols,
		rows: rows,
		seq:  hdtKittySeq,
	}
	for len(hdtKittyCache) > hdtKittyMaxBitmaps {
		var oldestKey hdtKittyCacheKey
		var oldestSeq uint64 = ^uint64(0)
		for ck, ce := range hdtKittyCache {
			if !ce.loading && ce.seq < oldestSeq {
				oldestSeq = ce.seq
				oldestKey = ck
			}
		}
		if oldestSeq == ^uint64(0) {
			break
		}
		delete(hdtKittyCache, oldestKey)
	}
}

func (a *App) hdtFetchKittyImage(st *hdtScreenState, imgID uint32) {
	if st == nil || st.backend == nil || st.paneID == "" || imgID == 0 {
		return
	}
	hostID, paneID, backend := st.hostID, st.paneID, st.backend
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
		defer cancel()
		raw, cols, rows, status, err := backend.KittyImage(ctx, paneID, imgID)
		if err != nil || status != 200 || len(raw) == 0 {
			hdtKittyStore(hostID, paneID, imgID, nil, 0, 0, 0, 0)
			a.update(func() {})
			return
		}
		cfg, _, err := image.DecodeConfig(strings.NewReader(string(raw)))
		if err != nil || cfg.Width <= 0 || cfg.Height <= 0 {
			hdtKittyStore(hostID, paneID, imgID, nil, 0, 0, 0, 0)
			a.update(func() {})
			return
		}
		bm, err := ui.DecodeBitmap(raw)
		if err != nil || bm == nil {
			hdtKittyStore(hostID, paneID, imgID, nil, 0, 0, 0, 0)
			a.update(func() {})
			return
		}
		hdtKittyStore(hostID, paneID, imgID, bm, float32(cfg.Width), float32(cfg.Height), cols, rows)
		a.update(func() {})
	}()
}

// hdtPaintKittyImages renders real GPU-accelerated Kitty Unicode placeholder images
// cleanly over their exact terminal cell coordinates.
func hdtPaintKittyImages(pt *ui.Painter, p *theme.Palette, hostID, paneID string, rows []*hdtRow, m hdtMetrics, x, y float32, clip ui.Rect, reqFetch func(uint32)) {
	first := max(0, int((clip.Y-y)/m.lh))
	last := min(len(rows), int((clip.Y+clip.H-y)/m.lh)+1)
	anyVisible := false
	for i := first; i < last; i++ {
		if len(rows[i].kitty) > 0 {
			anyVisible = true
			break
		}
	}
	if !anyVisible {
		return
	}

	// Scan extent (max col/row) across all loaded rows for any visible image ID
	// in case the server didn't provide X-Kitty-Cols / X-Kitty-Rows.
	type imgExtent struct{ cols, rows int }
	extents := map[uint32]imgExtent{}
	for _, rw := range rows {
		for _, kr := range rw.kitty {
			ex := extents[kr.id]
			if end := kr.imgCol0 + kr.count; end > ex.cols {
				ex.cols = end
			}
			if rEnd := kr.imgRow + 1; rEnd > ex.rows {
				ex.rows = rEnd
			}
			extents[kr.id] = ex
		}
	}

	placeholderDrawn := map[uint32]bool{}
	for i := first; i < last; i++ {
		rw := rows[i]
		if len(rw.kitty) == 0 {
			continue
		}
		rowY := y + float32(i)*m.lh
		for _, kr := range rw.kitty {
			bm, imgW, imgH, srvCols, srvRows, needFetch := hdtKittyLookup(hostID, paneID, kr.id)
			if needFetch && reqFetch != nil {
				reqFetch(kr.id)
			}
			ex := extents[kr.id]
			totalCols := max(srvCols, ex.cols)
			totalRows := max(srvRows, ex.rows)
			if totalCols <= 0 {
				totalCols = kr.imgCol0 + kr.count
			}
			if totalRows <= 0 {
				totalRows = kr.imgRow + 1
			}

			if bm == nil || imgW <= 0 || imgH <= 0 {
				// Subtle quiet placeholder box on the first visible strip of a loading/missing image.
				if !placeholderDrawn[kr.id] && kr.imgRow == 0 {
					placeholderDrawn[kr.id] = true
					boxW := float32(kr.count) * kr.cellW
					boxH := float32(totalRows) * m.lh
					pt.Fill(ui.Rect{X: x + kr.x, Y: rowY, W: boxW, H: boxH}, p.Muted.Alpha(0.28), 6)
				}
				continue
			}

			// Fit image into (totalCols*cellW x totalRows*m.lh) preserving aspect ratio.
			boxW := float32(totalCols) * kr.cellW
			boxH := float32(totalRows) * m.lh
			scale := min(boxW/imgW, boxH/imgH)
			dispW := imgW * scale
			dispH := imgH * scale

			// Visible strip for this row's placeholder run relative to placement origin.
			segX0 := float32(kr.imgCol0) * kr.cellW
			segX1 := float32(kr.imgCol0+kr.count) * kr.cellW
			segY0 := float32(kr.imgRow) * m.lh
			segY1 := float32(kr.imgRow+1) * m.lh

			// Clamp to the fitted image rectangle [0..dispW] x [0..dispH].
			cx0, cx1 := max(0, segX0), min(dispW, segX1)
			cy0, cy1 := max(0, segY0), min(dispH, segY1)
			if cx1 <= cx0 || cy1 <= cy0 {
				continue
			}
			src := ui.Rect{
				X: cx0 / scale,
				Y: cy0 / scale,
				W: (cx1 - cx0) / scale,
				H: (cy1 - cy0) / scale,
			}
			dst := ui.Rect{
				X: x + kr.x + (cx0 - segX0),
				Y: rowY + (cy0 - segY0),
				W: cx1 - cx0,
				H: cy1 - cy0,
			}
			pt.ImageRegion(bm, src, dst, ui.ImageOptions{})
		}
	}
}
