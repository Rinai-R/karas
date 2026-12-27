package transcript

import (
	"bytes"
	"errors"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"time"
)

// An explicit resume predates its terminal. Bind the record to the archived ID and cwd.
func ReadSavedOMP(file, cwd, id, overlay string) (*Page, error) {
	if !filepath.IsAbs(file) || !filepath.IsAbs(cwd) || id == "" || !strings.HasSuffix(file, "_"+id+".jsonl") {
		return nil, errHistoryOffset
	}
	var live liveState
	if overlay != "" {
		_, active, data, err := piSession(overlay, cwd)
		if err != nil {
			return nil, err
		}
		if active == id && data.Session.File == filepath.Base(file) {
			live = data
		}
	}
	page, err := readFile(binding{agent: "omp", file: file, cwd: cwd, id: id}, live)
	if page != nil {
		page.ResumeActive = live.Session.ID == id
	}
	return page, err
}

var exportHeading = regexp.MustCompile(`(?m)^## \[([0-9T:.Z-]+)\] (USER|ASSISTANT)\r?$`)

type OMPOrigins struct {
	Replies  []int64 `json:"replies,omitempty"`
	Mentions []int64 `json:"mentions,omitempty"`
	Inbox    bool    `json:"inbox,omitempty"`
	Router   bool    `json:"router,omitempty"`
}

var ownerReply = regexp.MustCompile(`^\[msg-router (?:主人|机主)发言 · 任务 #[0-9]+\] (?:主人|机主)刚在会话 feishu:oc_[a-zA-Z0-9_-]+(?::[^ ]+)? 里回了：`)

// Only a user envelope identifies a routed input. A chat ID quoted by either role is a reference.
func FindOMPOrigins(buf, chat []byte) OMPOrigins {
	var origin OMPOrigins
	if !bytes.Contains(buf, []byte("[msg-router ")) && !bytes.Contains(buf, []byte("[Arona] 飞书 ")) && (len(chat) == 0 || !bytes.Contains(buf, chat)) {
		return origin
	}
	var offset int64
	var first, mentioned bool
	for rest := buf; len(rest) > 0; {
		line, next, _ := bytes.Cut(rest, []byte{'\n'})
		if bytes.HasPrefix(line, []byte("## [")) && exportHeading.Match(line) {
			offset = int64(len(buf) - len(rest))
			first = bytes.HasSuffix(bytes.TrimSpace(line), []byte(" USER"))
			mentioned = false
			rest = next
			continue
		}
		rest = next
		if offset == 0 {
			continue
		}
		if !mentioned && len(chat) > 0 && bytes.Contains(line, chat) {
			origin.Mentions = append(origin.Mentions, offset)
			mentioned = true
		}
		if !first {
			continue
		}
		line = bytes.TrimSpace(line)
		if len(line) == 0 {
			continue
		}
		first = false
		if bytes.HasPrefix(line, []byte("[msg-router ")) {
			origin.Router = true
			if ownerReply.Match(line) {
				origin.Replies = append(origin.Replies, offset)
			}
		} else if bytes.HasPrefix(line, []byte("[Arona] 飞书 ")) {
			origin.Inbox = true
		}
	}
	return origin
}

// LoadOMPExport reuses the scratch buffer while linking a directory of text backups.
func LoadOMPExport(f *os.File, id string, buf []byte) ([]byte, os.FileInfo, error) {
	info, err := f.Stat()
	if err != nil || !info.Mode().IsRegular() || info.Size() > 16<<20 {
		return nil, nil, errHistoryOffset
	}
	if int64(cap(buf)) < info.Size() {
		buf = make([]byte, info.Size())
	}
	buf = buf[:info.Size()]
	if _, err := io.ReadFull(f, buf); err != nil {
		return nil, nil, err
	}
	end := bytes.Index(buf, []byte("\n---"))
	if end < 0 || !bytes.Contains(buf[:end+1], []byte("\n- id: `"+id+"`\n")) {
		return nil, nil, errors.New("OMP export ID mismatch")
	}
	return buf, info, nil
}

// ReadOMPExport pages through the text backup without manufacturing tool calls or session records.
func ReadOMPExport(f *os.File, id, version string, before, target int64) (*Page, error) {
	buf, info, err := LoadOMPExport(f, id, nil)
	if err != nil {
		return nil, err
	}
	key := id + ":" + strconv.FormatInt(info.ModTime().UnixNano(), 10) + ":" + strconv.FormatInt(info.Size(), 10)
	if before < 0 || before > info.Size() || target < 0 || before > 0 && target > 0 || (target != 0 || before != 0) && version != key {
		return nil, errHistoryOffset
	}
	end := int64(len(buf))
	if before > 0 {
		if !bytes.HasPrefix(buf[before:], []byte("## [")) {
			return nil, errHistoryOffset
		}
		end = before
	}
	rows := exportHeading.FindAllSubmatchIndex(buf[:end], -1)
	if len(rows) == 0 {
		return nil, errors.New("no messages in OMP text export")
	}
	p := &Page{Session: key, End: end}
	start := max(0, len(rows)-pageSize)
	if target != 0 {
		i := sort.Search(len(rows), func(i int) bool { return int64(rows[i][0]) >= target })
		if i == len(rows) || int64(rows[i][0]) != target {
			return nil, errHistoryOffset
		}
		// Leave context on both sides without mounting every intervening page.
		start = min(start, max(0, i-pageSize/3))
		if next := start + pageSize; next < len(rows) {
			p.Next = int64(rows[next][0])
			end, p.End = p.Next, p.Next
			rows = rows[:next]
		}
	} else if before == 0 && start > 0 {
		for i, row := range rows {
			if buf[row[4]] != 'U' {
				continue
			}
			stop := len(buf)
			if i+1 < len(rows) {
				stop = rows[i+1][0]
			}
			text := turnTitle(string(bytes.TrimSpace(buf[row[1]:stop])))
			p.Turns = append(p.Turns, Turn{ID: id + ":" + strconv.Itoa(row[0]), Offset: int64(row[0]), Text: text})
		}
	}
	if start > 0 {
		rows = rows[start:]
		p.Start = int64(rows[0][0])
	}
	p.Messages = make([]Message, 0, len(rows))
	for i, row := range rows {
		stamp := string(buf[row[2]:row[3]])
		if _, err := time.Parse(time.RFC3339Nano, stamp); err != nil {
			return nil, errors.New("invalid timestamp in OMP export")
		}
		stop := int(end)
		if i+1 < len(rows) {
			stop = rows[i+1][0]
		}
		text := string(bytes.TrimSpace(buf[row[1]:stop]))
		kind := "assistant"
		if buf[row[4]] == 'U' {
			kind = "user"
			text = hdcDisplayQueued(text)
		}
		p.Messages = append(p.Messages, Message{ID: id + ":" + strconv.Itoa(row[0]), Offset: int64(row[0]), Kind: kind, Time: stamp, Text: clean(text, 64<<10)})
	}
	return p, nil
}
