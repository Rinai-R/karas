package transcript

import (
	"bytes"
	"errors"
	"os"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma"
	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// Adapted from yetone/alma server-go/internal/herdrtranscript/transcript.go
// (ReadBefore, firstChunk and lineStart). See LICENSE.alma.
const historyMaxBytes = 256 << 20

var errHistoryOffset = errors.New("invalid or stale transcript offset")

// The live reader has already verified every complete line through r.offset.
func (r *reader) historyFile(offset int64) (*os.File, error) {
	if !r.identified || r.info == nil || offset < r.first || offset > r.offset {
		return nil, errHistoryOffset
	}
	f, err := regular(r.file)
	if err != nil {
		return nil, err
	}
	info, err := f.Stat()
	if err != nil || !os.SameFile(info, r.info) || info.Size() != r.info.Size() || !info.ModTime().Equal(r.info.ModTime()) {
		f.Close()
		return nil, errHistoryOffset
	}
	if offset > 0 {
		var prev [1]byte
		if _, err := f.ReadAt(prev[:], offset-1); err != nil || prev[0] != '\n' {
			f.Close()
			return nil, errHistoryOffset
		}
	}
	return f, nil
}

// A byte window can start inside a line. Never decode a suffix as a record.
func historyLineStart(f *os.File, first, at, end int64) (int64, error) {
	if at <= first {
		return first, nil
	}
	const step = 64 * 1024
	buf := make([]byte, min(step, end-at+1))
	for lo := at - 1; lo < end; lo += int64(len(buf)) {
		n := min(int64(len(buf)), end-lo)
		if _, err := f.ReadAt(buf[:n], lo); err != nil {
			return 0, err
		}
		if i := bytes.IndexByte(buf[:n], '\n'); i >= 0 {
			return lo + int64(i) + 1, nil
		}
	}
	return end, nil
}

// Called on a private decoder. Remember the first emitted line so a decoder
// eviction cannot turn a full page into a false end of history.
func (r *reader) historySpan(f *os.File, start, end int64, pending []*alma.Tool) (int64, error) {
	scan := transcriptLines(f, start, end)
	first := end
	r.offset = start
	for scan.Scan() {
		line := scan.Bytes()
		r.lineOffset = r.offset
		r.offset += int64(len(line)) + 1
		if raw, err := jsonx.Parse(line); err == nil {
			if e, ok := jsonx.AsObject(raw); ok && !r.accept(e, line) {
				return 0, errHistoryOffset
			}
		}
		if pending != nil {
			for len(pending) > 0 && pending[0].Done() && !pending[0].ShellRunning() {
				pending = pending[1:]
			}
			if len(pending) == 0 || r.offset-start >= historyMaxBytes {
				return 0, nil
			}
		} else if first == end && len(r.decoder.Items()) > 0 {
			first = r.lineOffset
		}
	}
	if err := scan.Err(); err != nil {
		return 0, err
	}
	if r.offset != end {
		return 0, errHistoryOffset
	}
	return first, nil
}

// Results belong to the page containing the call, even when they were read
// on a newer page. Keep that page in place while the decoder resolves them.
func (r *reader) historyResults(f *os.File, end int64, want int) error {
	items := r.decoder.Items()
	var pending []*alma.Tool
	for i := len(items) - 1; i >= 0; i-- {
		it := items[i]
		if want <= 0 && it.Offset != items[i+1].Offset {
			break
		}
		if it.Kind == "tool" && (!it.Tool.Done() || it.Tool.ShellRunning()) {
			pending = append(pending, it.Tool)
		}
		if it.Kind != "notice" { // snapshot can suppress waiting notices
			want--
		}
	}
	if len(pending) == 0 {
		return nil
	}
	r.decoder.HoldPage()
	_, err := r.historySpan(f, r.offset, end, pending)
	return err
}

func (r *reader) history(before int64, want int) ([]Message, int64, error) {
	if want <= 0 || want > alma.Limit {
		return nil, 0, errors.New("invalid transcript page size")
	}
	f, err := r.historyFile(before)
	if err != nil {
		return nil, 0, err
	}
	defer f.Close()
	var jobFile func(string, string) string
	if r.agent == "claude" {
		jobFile = r.claudeOutput
	}
	chunk := min(2<<20, max(64*1024, int64(want)*8*1024))
	for {
		start, err := historyLineStart(f, r.first, before-chunk, before)
		if err != nil {
			return nil, 0, err
		}
		page := reader{binding: r.binding, identified: true, first: r.first, decoder: alma.NewDecoder(jobFile)}
		first, err := page.historySpan(f, start, before, nil)
		if err != nil {
			return nil, 0, err
		}
		items := page.decoder.Items()
		if len(items) < want && start > r.first && chunk < historyMaxBytes {
			chunk = min(chunk*4, historyMaxBytes)
			continue
		}
		if before < r.offset {
			if err := page.historyResults(f, r.offset, want); err != nil {
				return nil, 0, err
			}
		}
		messages := snapshot(page.decoder)
		if len(items) > 0 && items[0].Offset > first {
			start = items[0].Offset
		}
		if len(messages) > want {
			i := len(messages) - want
			for i > 0 && messages[i-1].Offset == messages[i].Offset {
				i--
			}
			if i > 0 {
				messages = messages[i:]
				start = messages[0].Offset
			}
		}
		if start == r.first {
			start = 0
		}
		return messages, start, nil
	}
}

func (r *reader) historyImage(offset int64, id string) (string, error) {
	if id == "" || offset == r.offset {
		return "", errHistoryOffset
	}
	f, err := r.historyFile(offset)
	if err != nil {
		return "", err
	}
	defer f.Close()
	scan := transcriptLines(f, offset, r.offset)
	if !scan.Scan() {
		if err := scan.Err(); err != nil {
			return "", err
		}
		return "", errHistoryOffset
	}
	raw, err := jsonx.Parse(scan.Bytes())
	e, ok := jsonx.AsObject(raw)
	if err != nil || !ok || r.agent == "claude" && (e.Val("isSidechain") == true || e.Val("sessionId") != r.id) {
		return "", errHistoryOffset
	}
	if im := alma.FindRecordImage(e, r.agent, offset, id); im != nil {
		return im.DataURL(r.file, r.agent)
	}
	return "", errors.New("transcript image not found")
}
