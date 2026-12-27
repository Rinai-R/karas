package alma

// Adapted from yetone/alma server-go/internal/herdrtranscript/{images,parse_pi}.go.
// Keep Alma's content keys, but resolve bytes from the validated source record on demand.

import (
	"bufio"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"io"
	"io/fs"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// Matches Karas uploads and leaves room for base64 and relay framing on mobile.
const maxBlobImageBytes = 6 << 20

var (
	imageExt    = map[string]string{"image/png": "png", "image/jpeg": "jpg", "image/gif": "gif", "image/webp": "webp"}
	reImageName = regexp.MustCompile(`^[0-9a-f]{32}\.(png|jpg|gif|webp)$`)
	reBlobRef   = regexp.MustCompile(`^blob:sha256:([a-f0-9]{64})$`)
	errImage    = errors.New("image unavailable or invalid")
)

func piBlobHash(data string) (string, bool) {
	if len(data) == len("blob:sha256:")+64 && reBlobRef.MatchString(data) {
		return data[len("blob:sha256:"):], true
	}
	return "", false
}

func (p *Decoder) imageRef(hash, mt, data string) *Image {
	ext, ok := imageExt[mt]
	if !ok {
		return nil
	}
	// A media type sliced from a data URL would retain the entire payload.
	im := &Image{ID: hash[:32] + "." + ext, MediaType: strings.Clone(mt), Offset: p.offset}
	if p.imageID == im.ID {
		im.data = data
	}
	return im
}

func (p *Decoder) inlineImage(data, mt string) *Image {
	if strings.HasPrefix(data, "data:") {
		comma := strings.IndexByte(data, ',')
		if comma < 0 || comma > 32 {
			return nil
		}
		m := reDataURL.FindStringSubmatch(data[:comma+1])
		if m == nil || mt != "" && mt != m[1] {
			return nil
		}
		mt, data = m[1], data[comma+1:]
	}
	if imageExt[mt] == "" || len(data) < 12 || len(data) > base64.StdEncoding.EncodedLen(maxBlobImageBytes) {
		return nil
	}
	// Check the signature without expanding the full image during transcript scans.
	var header [24]byte
	n, err := base64.RawStdEncoding.Decode(header[:], []byte(strings.TrimRight(data[:min(32, len(data))], "=")))
	if err != nil || http.DetectContentType(header[:n]) != mt {
		return nil
	}
	sum := sha256.Sum256([]byte(data))
	return p.imageRef(hex.EncodeToString(sum[:16]), mt, data)
}

func (it *Item) FindImage(id string) *Image {
	for i := range it.Images {
		if it.Images[i].ID == id {
			return &it.Images[i]
		}
	}
	if it.Tool != nil {
		images, _ := it.Tool.vals["result_images"].([]Image)
		for i := range images {
			if images[i].ID == id {
				return &images[i]
			}
		}
	}
	return nil
}

// A single-record lookup sees the result even if the original call is on a different page.
func (p *Decoder) resultItem(id string) *Item {
	item := p.call(id)
	if item == nil && id != "" && p.imageID != "" {
		item = &Item{Kind: "tool", Tool: newTool("id", id)}
		p.push(item)
	}
	return item
}

// FindRecordImage reuses the agent's visibility and content rules on one authorized JSONL row.
func FindRecordImage(e *jsonx.Object, agent string, offset int64, id string) *Image {
	if e == nil || offset < 0 || !reImageName.MatchString(id) || privateBlock(e) {
		return nil
	}
	p := NewDecoder(nil)
	p.imageID = id
	p.SetOffset(offset)
	switch agent {
	case "omp", "pi":
		p.Pi(e)
	case "claude":
		p.Claude(e)
	case "codex":
		p.Codex(e, nil)
	}
	for _, item := range p.items {
		if im := item.FindImage(id); im != nil {
			return im
		}
	}
	return nil
}

func (im *Image) record(path, agent string) *Image {
	if !filepath.IsAbs(path) || im.Offset < 0 {
		return nil
	}
	f, err := openImageSource(filepath.Dir(path), filepath.Base(path))
	if err != nil {
		return nil
	}
	defer f.Close()
	scan := bufio.NewScanner(io.NewSectionReader(f, im.Offset, 32<<20))
	scan.Buffer(nil, 32<<20)
	if !scan.Scan() {
		return nil
	}
	raw, err := jsonx.Parse(scan.Bytes())
	if err != nil {
		return nil
	}
	e, _ := jsonx.AsObject(raw)
	return FindRecordImage(e, agent, im.Offset, im.ID)
}

// DataURL takes a host-validated session path. A client ID never becomes a path.
func (im *Image) DataURL(transcriptPath, agent string) (string, error) {
	if im.data == "" {
		im = im.record(transcriptPath, agent)
		if im == nil {
			return "", errImage
		}
	}
	if hash, ok := piBlobHash(im.data); ok {
		raw := readPiBlob(transcriptPath, agent, hash, im.MediaType)
		return imageURL(raw, im.MediaType)
	}
	encoding := base64.StdEncoding
	if len(im.data)%4 != 0 {
		encoding = base64.RawStdEncoding
	}
	raw, err := encoding.DecodeString(im.data)
	if err != nil {
		return "", errImage
	}
	if encoding == base64.StdEncoding && !strings.ContainsAny(im.data, "\r\n") && validImage(raw, im.MediaType) {
		return "data:" + im.MediaType + ";base64," + im.data, nil
	}
	return imageURL(raw, im.MediaType)
}

func validImage(raw []byte, mt string) bool {
	return len(raw) > 0 && len(raw) <= maxBlobImageBytes && imageExt[mt] != "" && http.DetectContentType(raw) == mt
}

func imageURL(raw []byte, mt string) (string, error) {
	if !validImage(raw, mt) {
		return "", errImage
	}
	var url strings.Builder
	url.Grow(len("data:;base64,") + len(mt) + base64.StdEncoding.EncodedLen(len(raw)))
	url.WriteString("data:" + mt + ";base64,")
	enc := base64.NewEncoder(base64.StdEncoding, &url)
	_, _ = enc.Write(raw)
	_ = enc.Close()
	return url.String(), nil
}

func readPiBlob(transcriptPath, agent, hash, mt string) []byte {
	ext, ok := imageExt[mt]
	if !ok || !filepath.IsAbs(transcriptPath) || (agent != "pi" && agent != "omp") {
		return nil
	}
	var dirs []string
	cur := filepath.Dir(transcriptPath)
	for range 5 {
		if filepath.Base(cur) == "sessions" {
			dirs = append(dirs, filepath.Join(filepath.Dir(cur), "blobs"))
			break
		}
		parent := filepath.Dir(cur)
		if parent == cur {
			break
		}
		cur = parent
	}
	dirs = append(dirs, filepath.Join(filepath.Dir(transcriptPath), "blobs"))
	// Karas passes --session-dir; OMP still writes blobs under the agent directory.
	root := os.Getenv("PI_CODING_AGENT_DIR")
	if root == "" {
		if home, err := os.UserHomeDir(); err == nil {
			root = filepath.Join(home, "."+agent, "agent")
		}
	}
	if filepath.IsAbs(root) {
		dirs = append(dirs, filepath.Join(root, "blobs"))
	}
	names := [2]string{hash, hash + "." + ext}
	for _, dir := range dirs {
		for _, name := range names {
			raw := readImageFile(dir, name)
			if len(raw) > 0 {
				sum := sha256.Sum256(raw)
				if hex.EncodeToString(sum[:]) == hash {
					return raw
				}
			}
		}
	}
	return nil
}

func openImageSource(dir, name string) (*os.File, error) {
	if !filepath.IsAbs(dir) || !filepath.IsLocal(name) || filepath.Base(name) != name || strings.ContainsAny(name, `\/:`) {
		return nil, errImage
	}
	st, err := os.Lstat(dir)
	if err != nil || !st.IsDir() {
		return nil, errImage
	}
	root, err := os.OpenRoot(dir)
	if err != nil {
		return nil, errImage
	}
	defer root.Close()
	if opened, err := root.Stat("."); err != nil || !os.SameFile(opened, st) {
		return nil, errImage
	}
	return openRootImage(root, name)
}

func openRootImage(root *os.Root, name string) (*os.File, error) {
	st, err := root.Lstat(name)
	if err != nil || !st.Mode().IsRegular() {
		return nil, errImage
	}
	f, err := root.Open(name)
	if err != nil {
		return nil, errImage
	}
	if opened, err := f.Stat(); err != nil || !os.SameFile(opened, st) {
		f.Close()
		return nil, errImage
	}
	return f, nil
}

func readImageFile(dir, name string) []byte {
	return readImage(openImageSource(dir, name))
}

// WorkspaceImageURL reads only static raster files below the session's workspace root.
func WorkspaceImageURL(root *os.Root, name string) (string, error) {
	mt := rasterMediaType(name)
	if mt == "" || !fs.ValidPath(name) || strings.ContainsAny(name, `\:`) {
		return "", errImage
	}
	return imageURL(readImage(openRootImage(root, name)), mt)
}

func readImage(f *os.File, err error) []byte {
	if err != nil {
		return nil
	}
	defer f.Close()
	st, err := f.Stat()
	if err != nil || st.Size() <= 0 || st.Size() > maxBlobImageBytes {
		return nil
	}
	raw := make([]byte, st.Size())
	if _, err := io.ReadFull(f, raw); err != nil {
		return nil
	}
	return raw
}
