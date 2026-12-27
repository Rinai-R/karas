package herdr

import (
	"bytes"
	"encoding/base64"
	"image"
	"image/color"
	"image/png"
	"testing"
)

func TestExtractKittyImagesAndCache(t *testing.T) {
	img := image.NewNRGBA(image.Rect(0, 0, 12, 8))
	for y := 0; y < 8; y++ {
		for x := 0; x < 12; x++ {
			img.SetNRGBA(x, y, color.NRGBA{R: 0x33, G: 0x99, B: 0xee, A: 0xff})
		}
	}
	var pngBuf bytes.Buffer
	if err := png.Encode(&pngBuf, img); err != nil {
		t.Fatal(err)
	}
	b64 := base64.StdEncoding.EncodeToString(pngBuf.Bytes())
	mid := len(b64) / 2
	raw := "\x1b_Ga=t,f=100,q=2,i=11923932,m=1;" + b64[:mid] + "\x1b\\" +
		"\x1b_Gm=0;" + b64[mid:] + "\x1b\\" +
		"\x1b_Ga=p,U=1,q=2,i=11923932,p=11923932,c=75,r=20\x1b\\"

	imgs, places := ExtractKittyImages(raw)
	if len(imgs) != 1 || !bytes.Equal(imgs[11923932], pngBuf.Bytes()) {
		t.Fatalf("expected decoded PNG for image 11923932, got keys=%d", len(imgs))
	}
	if pl := places[11923932]; pl != [2]int{75, 20} {
		t.Fatalf("expected placement 75x20, got %v", pl)
	}

	var cache kittyImageCache
	cache.record("t6", raw)
	got, cols, rows, ok := cache.get("t6", 11923932)
	if !ok || cols != 75 || rows != 20 || !bytes.Equal(got, pngBuf.Bytes()) {
		t.Fatalf("cache mismatch: ok=%v cols=%d rows=%d len=%d", ok, cols, rows, len(got))
	}

	// Verify incremental streaming parser across tiny 7-byte boundaries.
	cs := &CoreSource{}
	stream := []byte("prefix text " + raw + " suffix")
	for i := 0; i < len(stream); i += 7 {
		cs.FeedKittyStream("hc:t6", stream[i:min(i+7, len(stream))])
	}
	got2, cols2, rows2, ok2 := cs.kitty.get("t6", 11923932)
	if !ok2 || cols2 != 75 || rows2 != 20 || !bytes.Equal(got2, pngBuf.Bytes()) {
		t.Fatalf("stream cache mismatch: ok=%v cols=%d rows=%d len=%d", ok2, cols2, rows2, len(got2))
	}
}
