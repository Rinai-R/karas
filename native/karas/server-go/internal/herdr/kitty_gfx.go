package herdr

import (
	"bytes"
	"compress/zlib"
	"encoding/base64"
	"image"
	"image/png"
	"io"
	"net/http"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/yetone/alma/server-go/internal/httpx"
)

const (
	kittyMaxImages     = 48
	kittyMaxTotalBytes = 48 << 20
	kittyMaxImageBytes = 16 << 20
	kittyMaxPixels     = 4096 * 4096
)

type kittyImageKey struct {
	pane string
	id   uint32
}

type kittyImageEntry struct {
	png  []byte
	cols int
	rows int
	seq  uint64
}

type kittyImageCache struct {
	mu          sync.Mutex
	entries     map[kittyImageKey]*kittyImageEntry
	totalBytes  int
	seq         uint64
	lastHydrate map[string]time.Time
	inflight    map[string]chan struct{}
	streams     map[string]*kittyStreamParser
}

type kittyStreamParser struct {
	mu    sync.Mutex
	state uint8 // 0=scan, 1=sawESC, 2=sawUnderscore, 3=inAPC, 4=inAPCEsc
	buf   []byte
	pend  *kittyPending
}

type kittyPending struct {
	keys map[string]string
	data []byte
}

// FeedKittyStream incrementally extracts Kitty Graphics Protocol APC payloads
// from live Hold stream chunks with near-zero overhead on normal text frames.
func (s *CoreSource) FeedKittyStream(terminal string, chunk []byte) {
	if s == nil || terminal == "" || len(chunk) == 0 {
		return
	}
	pane := fromCoreID(terminal)
	sp := s.kitty.streamFor(pane)
	sp.mu.Lock()
	if sp.state == 0 && bytes.IndexByte(chunk, 0x1b) < 0 {
		sp.mu.Unlock()
		return
	}
	var completedImgs map[uint32][]byte
	var completedPlaces map[uint32][2]int
	dispatch := func(body []byte) {
		ctl, payload, _ := strings.Cut(string(body), ";")
		keys := map[string]string{}
		for _, kv := range strings.Split(ctl, ",") {
			if k, v, ok := strings.Cut(kv, "="); ok {
				keys[k] = v
			}
		}
		if sp.pend != nil {
			if len(sp.pend.data)+len(payload) <= kittyMaxImageBytes*4/3 {
				sp.pend.data = append(sp.pend.data, payload...)
			} else {
				sp.pend = nil
				return
			}
			if keys["m"] != "1" {
				p := sp.pend
				sp.pend = nil
				kittyApplyCommand(p.keys, p.data, &completedImgs, &completedPlaces)
			}
			return
		}
		if keys["m"] == "1" {
			sp.pend = &kittyPending{keys: keys, data: append([]byte(nil), payload...)}
			return
		}
		kittyApplyCommand(keys, []byte(payload), &completedImgs, &completedPlaces)
	}
	for i := 0; i < len(chunk); i++ {
		b := chunk[i]
		switch sp.state {
		case 0:
			if b == 0x1b {
				sp.state = 1
			}
		case 1:
			if b == '_' {
				sp.state = 2
			} else if b != 0x1b {
				sp.state = 0
			}
		case 2:
			if b == 'G' {
				sp.buf = sp.buf[:0]
				sp.state = 3
			} else if b == 0x1b {
				sp.state = 1
			} else {
				sp.state = 0
			}
		case 3:
			if b == 0x07 {
				dispatch(sp.buf)
				sp.buf = sp.buf[:0]
				sp.state = 0
			} else if b == 0x1b {
				sp.state = 4
			} else if len(sp.buf) < kittyMaxImageBytes*4/3+4096 {
				sp.buf = append(sp.buf, b)
			}
		case 4:
			if b == '\\' {
				dispatch(sp.buf)
				sp.buf = sp.buf[:0]
				sp.state = 0
			} else {
				if len(sp.buf) < kittyMaxImageBytes*4/3+4096 {
					sp.buf = append(sp.buf, 0x1b, b)
				}
				sp.state = 3
			}
		}
	}
	sp.mu.Unlock()
	if len(completedImgs) > 0 || len(completedPlaces) > 0 {
		s.kitty.storeParsed(pane, completedImgs, completedPlaces)
	}
}

func (c *kittyImageCache) streamFor(pane string) *kittyStreamParser {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.streams == nil {
		c.streams = map[string]*kittyStreamParser{}
	}
	sp := c.streams[pane]
	if sp == nil {
		if len(c.streams) > 64 {
			clear(c.streams)
		}
		sp = &kittyStreamParser{}
		c.streams[pane] = sp
	}
	return sp
}

func (c *kittyImageCache) record(pane, raw string) {
	if pane == "" || !strings.Contains(raw, "\x1b_G") {
		return
	}
	imgs, places := ExtractKittyImages(raw)
	c.storeParsed(pane, imgs, places)
}

func (c *kittyImageCache) storeParsed(pane string, imgs map[uint32][]byte, places map[uint32][2]int) {
	if len(imgs) == 0 && len(places) == 0 {
		return
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.entries == nil {
		c.entries = map[kittyImageKey]*kittyImageEntry{}
	}
	for id, pngBytes := range imgs {
		if len(pngBytes) == 0 || len(pngBytes) > kittyMaxImageBytes {
			continue
		}
		k := kittyImageKey{pane: pane, id: id}
		c.seq++
		if prev := c.entries[k]; prev != nil {
			c.totalBytes -= len(prev.png)
			prev.png = pngBytes
			prev.seq = c.seq
			if pl, ok := places[id]; ok {
				if pl[0] > 0 {
					prev.cols = pl[0]
				}
				if pl[1] > 0 {
					prev.rows = pl[1]
				}
			}
			c.totalBytes += len(pngBytes)
		} else {
			e := &kittyImageEntry{png: pngBytes, seq: c.seq}
			if pl, ok := places[id]; ok {
				e.cols, e.rows = pl[0], pl[1]
			}
			c.entries[k] = e
			c.totalBytes += len(pngBytes)
		}
	}
	for id, pl := range places {
		k := kittyImageKey{pane: pane, id: id}
		if e := c.entries[k]; e != nil {
			if pl[0] > 0 {
				e.cols = pl[0]
			}
			if pl[1] > 0 {
				e.rows = pl[1]
			}
		}
	}
	for len(c.entries) > kittyMaxImages || c.totalBytes > kittyMaxTotalBytes {
		var oldestKey kittyImageKey
		var oldestSeq uint64 = ^uint64(0)
		for k, e := range c.entries {
			if e.seq < oldestSeq {
				oldestSeq = e.seq
				oldestKey = k
			}
		}
		if oldestSeq == ^uint64(0) {
			break
		}
		c.totalBytes -= len(c.entries[oldestKey].png)
		delete(c.entries, oldestKey)
	}
}

func (c *kittyImageCache) get(pane string, id uint32) (pngBytes []byte, cols, rows int, ok bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if e := c.entries[kittyImageKey{pane: pane, id: id}]; e != nil {
		c.seq++
		e.seq = c.seq
		return e.png, e.cols, e.rows, true
	}
	return nil, 0, 0, false
}

func (c *kittyImageCache) beginHydrate(pane string) (done chan struct{}, wait chan struct{}) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if ch := c.inflight[pane]; ch != nil {
		return nil, ch
	}
	if c.lastHydrate == nil {
		c.lastHydrate = map[string]time.Time{}
	}
	now := time.Now()
	if prev, ok := c.lastHydrate[pane]; ok && now.Sub(prev) < 3*time.Second {
		return nil, nil
	}
	c.lastHydrate[pane] = now
	if c.inflight == nil {
		c.inflight = map[string]chan struct{}{}
	}
	ch := make(chan struct{})
	c.inflight[pane] = ch
	return ch, nil
}

func (c *kittyImageCache) endHydrate(pane string, ch chan struct{}) {
	c.mu.Lock()
	if c.inflight[pane] == ch {
		delete(c.inflight, pane)
	}
	c.mu.Unlock()
	close(ch)
}

func kittyApplyCommand(keys map[string]string, data []byte, imgs *map[uint32][]byte, places *map[uint32][2]int) {
	act := keys["a"]
	if act == "" {
		act = "t"
	}
	id64, _ := strconv.ParseUint(keys["i"], 10, 32)
	id := uint32(id64)
	if id == 0 {
		return
	}
	switch act {
	case "t", "T":
		if med := keys["t"]; med != "" && med != "d" {
			return
		}
		pngBytes := decodeKittyToPNG(keys, data)
		if len(pngBytes) == 0 {
			return
		}
		if *imgs == nil {
			*imgs = map[uint32][]byte{}
		}
		(*imgs)[id] = pngBytes
		c, _ := strconv.Atoi(keys["c"])
		r, _ := strconv.Atoi(keys["r"])
		if c > 0 || r > 0 {
			if *places == nil {
				*places = map[uint32][2]int{}
			}
			(*places)[id] = [2]int{c, r}
		}
	case "p":
		c, _ := strconv.Atoi(keys["c"])
		r, _ := strconv.Atoi(keys["r"])
		if c > 0 || r > 0 {
			if *places == nil {
				*places = map[uint32][2]int{}
			}
			(*places)[id] = [2]int{c, r}
		}
	}
}

// ExtractKittyImages extracts Kitty Graphics Protocol images (a=t/T, chunked or single)
// and virtual placement sizes (a=p,U=1,c=...,r=...) from a raw terminal attach stream.
func ExtractKittyImages(raw string) (map[uint32][]byte, map[uint32][2]int) {
	if !strings.Contains(raw, "\x1b_G") {
		return nil, nil
	}
	var (
		imgs   map[uint32][]byte
		places map[uint32][2]int
		pend   *kittyPending
	)
	i := 0
	for {
		rel := strings.Index(raw[i:], "\x1b_G")
		if rel < 0 {
			break
		}
		start := i + rel + 3
		end := -1
		nextI := len(raw)
		for j := start; j < len(raw); j++ {
			if raw[j] == 0x07 {
				end = j
				nextI = j + 1
				break
			}
			if raw[j] == 0x1b && j+1 < len(raw) && raw[j+1] == '\\' {
				end = j
				nextI = j + 2
				break
			}
		}
		if end < 0 {
			break
		}
		body := raw[start:end]
		i = nextI

		ctl, payload, _ := strings.Cut(body, ";")
		keys := map[string]string{}
		for _, kv := range strings.Split(ctl, ",") {
			if k, v, ok := strings.Cut(kv, "="); ok {
				keys[k] = v
			}
		}
		if pend != nil {
			if len(pend.data)+len(payload) <= kittyMaxImageBytes*4/3 {
				pend.data = append(pend.data, payload...)
			} else {
				pend = nil
				continue
			}
			if keys["m"] != "1" {
				p := pend
				pend = nil
				kittyApplyCommand(p.keys, p.data, &imgs, &places)
			}
			continue
		}
		if keys["m"] == "1" {
			pend = &kittyPending{keys: keys, data: append([]byte(nil), payload...)}
			continue
		}
		kittyApplyCommand(keys, []byte(payload), &imgs, &places)
	}
	return imgs, places
}

func decodeKittyToPNG(keys map[string]string, b64 []byte) []byte {
	if len(b64) == 0 {
		return nil
	}
	clean := b64
	if bytes.ContainsAny(b64, " \t\r\n") {
		clean = make([]byte, 0, len(b64))
		for _, c := range b64 {
			if c != ' ' && c != '\t' && c != '\r' && c != '\n' {
				clean = append(clean, c)
			}
		}
	}
	raw := make([]byte, base64.StdEncoding.DecodedLen(len(clean)))
	n, err := base64.StdEncoding.Decode(raw, clean)
	if err != nil {
		return nil
	}
	raw = raw[:n]
	if keys["o"] == "z" {
		zr, err := zlib.NewReader(bytes.NewReader(raw))
		if err != nil {
			return nil
		}
		defer zr.Close()
		raw, err = io.ReadAll(io.LimitReader(zr, kittyMaxPixels*4+1))
		if err != nil {
			return nil
		}
	}
	f := keys["f"]
	if f == "" {
		f = "32"
	}
	switch f {
	case "100":
		if len(raw) < 8 || !bytes.Equal(raw[:8], []byte{0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'}) {
			return nil
		}
		return raw
	case "24", "32":
		w, _ := strconv.Atoi(keys["s"])
		h, _ := strconv.Atoi(keys["v"])
		bpp := 4
		if f == "24" {
			bpp = 3
		}
		if w <= 0 || h <= 0 || w*h > kittyMaxPixels || len(raw) < w*h*bpp {
			return nil
		}
		img := image.NewNRGBA(image.Rect(0, 0, w, h))
		if bpp == 4 {
			copy(img.Pix, raw)
		} else {
			for p := 0; p < w*h; p++ {
				copy(img.Pix[p*4:p*4+3], raw[p*3:p*3+3])
				img.Pix[p*4+3] = 255
			}
		}
		var buf bytes.Buffer
		if err := png.Encode(&buf, img); err != nil {
			return nil
		}
		return buf.Bytes()
	}
	return nil
}

// kittyImageRoute serves GET /api/herdr/kitty-image?pane=<paneID>&id=<imageID>.
func (s *Service) kittyImageRoute(w http.ResponseWriter, r *http.Request, _ []byte, _ bool) error {
	if s.Runtime == nil || s.Runtime.CoreSource == nil {
		httpx.JSON(w, r, http.StatusNotFound, obj("error", "not found"))
		return nil
	}
	q := r.URL.Query()
	pane := fromCoreID(strings.TrimSpace(q.Get("pane")))
	id64, err := strconv.ParseUint(strings.TrimSpace(q.Get("id")), 10, 32)
	if pane == "" || err != nil || id64 == 0 {
		httpx.JSON(w, r, http.StatusBadRequest, obj("error", "invalid pane or image id"))
		return nil
	}
	id := uint32(id64)
	cs := s.Runtime.CoreSource
	pngBytes, cols, rows, ok := cs.kitty.get(pane, id)
	if !ok {
		if done, wait := cs.kitty.beginHydrate(pane); done != nil {
			if kc, okClient := cs.client.(interface {
				ObserveKitty(terminal string, timeout time.Duration) (string, error)
			}); okClient {
				if raw, err := kc.ObserveKitty(pane, 1800*time.Millisecond); err == nil {
					cs.kitty.record(pane, raw)
				}
			}
			cs.kitty.endHydrate(pane, done)
			pngBytes, cols, rows, ok = cs.kitty.get(pane, id)
		} else if wait != nil {
			select {
			case <-wait:
				pngBytes, cols, rows, ok = cs.kitty.get(pane, id)
			case <-r.Context().Done():
			}
		}
	}
	if !ok {
		httpx.JSON(w, r, http.StatusNotFound, obj("error", "image not found"))
		return nil
	}
	w.Header().Set("Content-Type", "image/png")
	w.Header().Set("Cache-Control", "private, max-age=3600")
	if cols > 0 {
		w.Header().Set("X-Kitty-Cols", strconv.Itoa(cols))
	}
	if rows > 0 {
		w.Header().Set("X-Kitty-Rows", strconv.Itoa(rows))
	}
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write(pngBytes)
	return nil
}
