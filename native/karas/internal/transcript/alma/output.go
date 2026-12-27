package alma

import (
	"io"
	"os"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

func readAt(f *os.File, pos, n int64) ([]byte, error) {
	buf := make([]byte, n)
	read := 0
	for int64(read) < n {
		k, err := f.ReadAt(buf[read:], pos+int64(read))
		read += k
		if err == io.EOF || (err == nil && k == 0) {
			break
		}
		if err != nil {
			return nil, err
		}
	}
	return buf[:read], nil
}

// OutputTail reads an already validated Claude background task file.
func OutputTail(f *os.File) string {
	st, err := f.Stat()
	if err != nil || !st.Mode().IsRegular() {
		return ""
	}
	size := st.Size()
	head, err := readAt(f, 0, min(size, 2))
	if err != nil {
		return ""
	}
	if string(head) == `{"` {
		return lastAssistantText(f, size)
	}
	n := min(size, 8000)
	buf, err := readAt(f, size-n, n)
	if err != nil {
		return ""
	}
	text := stripANSI(jsonx.DecodeUTF8(buf))
	if n < size {
		text = "…" + text[strings.IndexByte(text, '\n')+1:]
	}
	return trim(text)
}

// lastAssistantText: a subagent's output file is its JSONL transcript; its
// last words.
func lastAssistantText(f *os.File, size int64) string {
	n := min(size, 512*1024)
	buf, err := readAt(f, size-n, n)
	if err != nil {
		return ""
	}
	lines := strings.Split(jsonx.DecodeUTF8(buf), "\n")
	for i := len(lines) - 1; i >= 0; i-- {
		line := trim(lines[i])
		if !strings.HasPrefix(line, "{") || !strings.Contains(line, `"assistant"`) {
			continue
		}
		if text := assistantText(line); text != "" {
			return text
		}
	}
	return ""
}

func assistantText(line string) string {
	rec, ok := parseJSONString(line)
	if !ok || !is(rec, "type", "assistant") {
		return ""
	}
	content, ok := get(get(rec, "message"), "content").([]any)
	if !ok {
		return ""
	}
	var parts []string
	for _, b := range content {
		if b == nil {
			return "" // `b.type` of null throws; the catch skips the line
		}
		if s, ok := get(b, "text").(string); ok && is(b, "type", "text") {
			parts = append(parts, s)
		}
	}
	return trim(join(parts, "\n"))
}
