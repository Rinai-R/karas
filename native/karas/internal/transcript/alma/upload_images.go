package alma

import (
	"path/filepath"
	"regexp"
	"strings"
)

// workspaceCall("upload") names each file <uuid>-<original filename>.
var uploadImageName = regexp.MustCompile(`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}-[^/\\:\x00-\x1f]+$`)

func uploadMediaType(name string) string {
	if len(name) > 37+180 || !uploadImageName.MatchString(name) || !filepath.IsLocal(name) {
		return ""
	}
	return rasterMediaType(name)
}

func rasterMediaType(name string) string {
	switch strings.ToLower(filepath.Ext(name)) {
	case ".png":
		return "image/png"
	case ".jpg", ".jpeg":
		return "image/jpeg"
	case ".gif":
		return "image/gif"
	case ".webp":
		return "image/webp"
	}
	return ""
}

// UploadImages recognizes only standalone lines inserted by Karas for this workspace.
func UploadImages(text, dir string) (string, []Image) {
	if !filepath.IsAbs(dir) || !strings.Contains(text, dir) {
		return text, nil
	}
	var images []Image
	var kept []string
	for line := range strings.SplitSeq(text, "\n") {
		name := filepath.Base(line)
		if mt := uploadMediaType(name); mt != "" && line == filepath.Join(dir, name) {
			images = append(images, Image{ID: "upload:" + name, MediaType: mt})
		} else {
			kept = append(kept, line)
		}
	}
	if len(images) == 0 {
		return text, nil
	}
	return strings.Join(kept, "\n"), images
}

// UploadDataURL takes the upload directory derived by the host from the authorized workspace.
func UploadDataURL(dir, id string) (string, error) {
	name, ok := strings.CutPrefix(id, "upload:")
	mt := uploadMediaType(name)
	if !ok || mt == "" {
		return "", errImage
	}
	return imageURL(readImageFile(dir, name), mt)
}
