package app

import (
	"bytes"
	"image"
	"image/color"
	"image/png"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/egoist/mygo/ui"

	"github.com/yetone/alma/desktop-native/internal/herdr"
	"github.com/yetone/alma/desktop-native/internal/theme"
)

func TestHdtKittyUnicodePlaceholdersAndGPUImageRender(t *testing.T) {
	// Image ID 11923932 = 0xB5F1DC -> RGB(181, 241, 220)
	// Row 0 = diacritic[0] (0x0305), Col 0..2 = diacritic[0..2] (0x0305, 0x030D, 0x030E)
	line := "\x1b[38;2;181;241;220m" +
		"\U0010eeee\u0305\u0305" +
		"\U0010eeee\u0305\u030d" +
		"\U0010eeee\u0305\u030e" +
		"\x1b[0m"
	spans := herdr.ParseAnsi(line)
	rw := hdtShapeRow(spans, theme.FontMono, 13)

	// No U+10EEEE tofu or combining marks may remain in shaped text!
	if strings.ContainsRune(string(rw.text), hdtKittyPlaceholder) {
		t.Fatalf("U+10EEEE leaked into terminal row text: %q", string(rw.text))
	}
	if string(rw.text) != "   " {
		t.Fatalf("expected 3 space placeholders preserving cell alignment, got %q", string(rw.text))
	}
	if len(rw.kitty) != 1 {
		t.Fatalf("expected 1 coalesced kitty run, got %+v", rw.kitty)
	}
	kr := rw.kitty[0]
	if kr.id != 11923932 || kr.imgRow != 0 || kr.imgCol0 != 0 || kr.count != 3 {
		t.Fatalf("unexpected kitty run: %+v", kr)
	}

	// Verify MSB 3rd diacritic (e.g. index 1 = 0x030D -> +0x01000000) and implicit col increment.
	line2 := "\x1b[38;2;0;0;5m\U0010eeee\u030d\u0305\u030d\U0010eeee\x1b[0m"
	rw2 := hdtShapeRow(herdr.ParseAnsi(line2), theme.FontMono, 13)
	if len(rw2.kitty) != 1 || rw2.kitty[0].id != 0x01000005 || rw2.kitty[0].imgRow != 1 || rw2.kitty[0].imgCol0 != 0 || rw2.kitty[0].count != 2 {
		t.Fatalf("MSB/implicit-col run mismatch: %+v", rw2.kitty)
	}

	// Verify Backend.KittyImage + hdtPaintKittyImages render without panics.
	img := image.NewNRGBA(image.Rect(0, 0, 20, 10))
	for y := 0; y < 10; y++ {
		for x := 0; x < 20; x++ {
			img.SetNRGBA(x, y, color.NRGBA{R: 0x22, G: 0xcc, B: 0x77, A: 0xff})
		}
	}
	var pngBuf bytes.Buffer
	_ = png.Encode(&pngBuf, img)
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/herdr/kitty-image" || r.URL.Query().Get("id") != "11923932" {
			http.NotFound(w, r)
			return
		}
		w.Header().Set("Content-Type", "image/png")
		w.Header().Set("X-Kitty-Cols", "3")
		w.Header().Set("X-Kitty-Rows", "1")
		_, _ = w.Write(pngBuf.Bytes())
	}))
	defer srv.Close()

	b := herdr.BackendFor("local", srv.URL, "")
	raw, cols, rows, status, err := b.KittyImage(t.Context(), "hc:t6", 11923932)
	if err != nil || status != 200 || cols != 3 || rows != 1 || !bytes.Equal(raw, pngBuf.Bytes()) {
		t.Fatalf("KittyImage failed: err=%v status=%d cols=%d rows=%d len=%d", err, status, cols, rows, len(raw))
	}
	bm, err := ui.DecodeBitmap(raw)
	if err != nil || bm == nil {
		t.Fatalf("DecodeBitmap: %v", err)
	}
	hdtKittyStore("local", "hc:t6", 11923932, bm, 20, 10, cols, rows)

	pal := theme.Dark()
	m := hdtMetricsFor(theme.FontMono, 13, 2)
	tt := ui.NewTester(func(c *ui.Context) {
		ui.Box(c).Size(300, 100).Draw(func(pt *ui.Painter, r ui.Rect) {
			hdtPaintKittyImages(pt, pal, "local", "hc:t6", []*hdtRow{rw}, m, r.X, r.Y, r, nil)
		})
	}, 300, 100)
	tt.Frame()
}
