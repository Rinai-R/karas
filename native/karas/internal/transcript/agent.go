package transcript

import (
	"errors"
	"os"
	"path/filepath"
	"strconv"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma"
	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// A final pi reply has the same ID as its live blocks. Rollout lines may
// repeat verbatim, so include position for IDs derived from line content.
func (m *Message) Key() string {
	if strings.HasPrefix(m.ID, "pi:") {
		return m.ID
	}
	return strconv.FormatInt(m.Offset, 10) + ":" + m.ID
}

// Subagent follows only children linked by the parent transcript. Claude
// writes adjacent metadata, OMP writes the parent file in the child header.
func (p *Page) Subagent(session, callID, child string) ([]Message, error) {
	if p == nil || p.reader == nil || session != p.Session || callID == "" {
		return nil, errHistoryOffset
	}
	r := p.reader
	var found *jsonx.Object
	for i := range p.Messages {
		m := &p.Messages[i]
		if m.Tool != nil && m.Tool.Val("id") == callID && m.Display != nil && m.Display.Kind == "agent" {
			found = m.Tool
			break
		}
	}
	if found == nil {
		return nil, errors.New("subagent is outside the active conversation")
	}
	var file string
	switch r.agent {
	case "claude":
		sub, err := alma.FindClaudeSubagent(r.file, callID)
		if err != nil || sub == nil {
			return nil, err
		}
		file = sub.File
	case "pi", "omp":
		if !launchID.MatchString(child) {
			return nil, nil
		}
		input, _ := jsonx.AsObject(found.Val("input"))
		tasks, _ := input.Val("tasks").([]any)
		allowed := child == callID || input.Val("name") == child || input.Val("resume") == child
		for _, raw := range tasks {
			task, _ := jsonx.AsObject(raw)
			allowed = allowed || task.Val("name") == child
		}
		if !allowed {
			return nil, nil
		}
		dir := strings.TrimSuffix(r.file, ".jsonl")
		if st, err := os.Lstat(dir); err != nil || !st.IsDir() {
			return nil, nil
		}
		file = filepath.Join(dir, child+".jsonl")
	default:
		return nil, nil
	}
	f, err := regular(file)
	if errors.Is(err, os.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return nil, err
	}
	if r.agent != "claude" {
		head := transcriptLines(f, 0, min(info.Size(), 256<<10))
		matched := false
		for head.Scan() {
			v, _ := jsonx.Parse(head.Bytes())
			e, _ := jsonx.AsObject(v)
			if e.Val("type") == "session" {
				parent := str(e.Val("parentSession"))
				matched = filepath.IsAbs(parent) && sameDir(parent, r.file)
				break
			}
		}
		if !matched {
			return nil, errors.New("subagent does not belong to this session")
		}
	}
	start, err := historyLineStart(f, 0, info.Size()-(4<<20), info.Size())
	if err != nil {
		return nil, err
	}
	decoder := alma.NewDecoder(nil)
	scan := transcriptLines(f, start, info.Size())
	for scan.Scan() {
		decoder.SetOffset(start)
		start += int64(len(scan.Bytes())) + 1
		raw, _ := jsonx.Parse(scan.Bytes())
		e, ok := jsonx.AsObject(raw)
		if !ok {
			continue
		}
		if r.agent == "claude" {
			e.Delete("isSidechain")
			decoder.Claude(e)
		} else {
			decoder.Pi(e)
			decoder.ObserveShell(e)
		}
	}
	if err := scan.Err(); err != nil {
		return nil, err
	}
	items := snapshot(decoder)
	return items[max(0, len(items)-pageSize):], nil
}
