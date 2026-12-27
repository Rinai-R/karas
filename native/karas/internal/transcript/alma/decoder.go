// Package alma adapts yetone/alma@236bf2a3123e3e25d2f0adc875e357172a795800
// server-go/internal/{herdrtranscript,jsonx} for Karas. See ../LICENSE.alma.
package alma

import (
	"strconv"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

const Limit = 500

// Decoder owns a single validated session. Results mutate their original call
// until the reader takes an immutable snapshot for the desktop and phone.
type Decoder struct {
	local   map[string]*Item
	jobs    map[string]*Item
	items   []*Item
	jobFile func(taskID, path string) string
	offset  int64
	block   int
	imageID string
	held    []*Item
	lines   bool
}

func NewDecoder(jobFile func(taskID, path string) string) *Decoder {
	return &Decoder{local: make(map[string]*Item), jobs: make(map[string]*Item), jobFile: jobFile}
}

func (p *Decoder) SetOffset(offset int64) {
	p.offset, p.block = offset, 0
	p.lines = true
}

func (p *Decoder) Items() []*Item {
	if p.held != nil {
		return p.held
	}
	start := max(0, len(p.items)-Limit)
	for p.lines && start > 0 && p.items[start-1].Offset == p.items[start].Offset {
		start--
	}
	return p.items[start:]
}

// HoldPage preserves the page while following late results in subsequent lines.
func (p *Decoder) HoldPage() {
	p.held = p.Items()
	p.items = nil
}

func (p *Decoder) push(items ...*Item) {
	for _, it := range items {
		it.Offset = p.offset
		if it.ID == "" || strings.HasPrefix(it.ID, ":") {
			it.ID = "line:" + strconv.FormatInt(p.offset, 10) + ":" + strconv.Itoa(p.block)
		}
		p.block++
		if len(p.items) >= 2*Limit && (!p.lines || it.Offset != p.items[len(p.items)-1].Offset) {
			drop := len(p.items) - Limit
			if p.held == nil {
				drop = len(p.items) - len(p.Items())
			}
			for _, old := range p.items[:drop] {
				if old.Kind == "tool" && p.local[old.Tool.ID()] == old {
					delete(p.local, old.Tool.ID())
				}
			}
			for key, item := range p.local {
				if item.Tool.name() == "codex-cell" && p.local[item.Tool.ID()] == nil && p.local[item.Tool.ID()+"#0"] == nil {
					delete(p.local, key)
				}
			}
			for id, job := range p.jobs {
				if p.local[job.Tool.ID()] != job {
					delete(p.jobs, id)
				}
			}
			n := copy(p.items, p.items[drop:])
			clear(p.items[n:])
			p.items = p.items[:n]
		}
		p.items = append(p.items, it)
	}
}

func (p *Decoder) call(id string) *Item {
	if id == "" {
		return nil
	}
	return p.local[id]
}

// OMP 19 often puts intent only on the originating tool call. Correlate
// by details.async.jobId so a shell script never becomes the card title.
func (p *Decoder) custom(id, tm, kind, text string, images []Image, details any) {
	if kind == "async-result" {
		jobs, _ := get(details, "jobs").([]any)
		for _, raw := range jobs {
			job, ok := jsonx.AsObject(raw)
			if !ok || !is(job, "type", "bash") || piCustomStr(job, "intent") != "" {
				continue
			}
			key := piCustomStr(job, "jobId")
			var intent string
			if call := p.jobs[key]; call != nil {
				intent = piCustomStr(call.Tool.Input(), "description")
			}
			label := piCustomStr(job, "label")
			if intent == "" && (len(label) > 72 || strings.ContainsAny(label, "\n;|")) {
				intent = key
			}
			if intent != "" {
				job.Set("intent", intent)
			}
		}
	}
	p.push(piCustomItems(id, tm, kind, text, images, details)...)
}
