package alma

import (
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// Image is HerdrChatImage with an RPC key and the position of its source record.
type Image struct {
	ID        string `json:"id"`
	MediaType string `json:"mediaType"`
	Offset    int64  `json:"offset,omitempty"`
	data      string // only populated during a single-image lookup
}

// Item is HerdrChatItem. Its keys are written in the order the TypeScript
// object literals create them: id, kind, time, from, summary, text,
// images, tool, queued, command. Every kind but "tool" has a text.
type Item struct {
	Offset  int64
	ID      string
	Kind    string
	Time    string // "" is undefined (`e.timestamp || undefined`)
	From    string // teammate; "" is undefined
	Summary string // teammate; "" is undefined
	Text    string
	Images  []Image // nil is undefined
	Tool    *Tool
	Queued  bool
	Command string // notice: "input" or "output"
}

// undef is a key the TypeScript assigned `undefined`: it holds its place
// in the key order and JSON.stringify leaves it out.
type undefT struct{}

var undef = undefT{}

// Tool is HerdrChatTool: its keys in the order they were first assigned.
type Tool struct {
	keys []string
	vals map[string]any
}

func newTool(kv ...any) *Tool {
	t := &Tool{vals: map[string]any{}}
	for i := 0; i < len(kv); i += 2 {
		t.set(kv[i].(string), kv[i+1])
	}
	return t
}

func (t *Tool) set(k string, v any) {
	if _, ok := t.vals[k]; !ok {
		t.keys = append(t.keys, k)
	}
	t.vals[k] = v
}

func (t *Tool) ID() string { s, _ := t.vals["id"].(string); return s }

func (t *Tool) name() string { s, _ := t.vals["name"].(string); return s }

func (t *Tool) Done() bool { b, _ := t.vals["done"].(bool); return b }

// Name is `tool.name`.
func (t *Tool) Name() string { return t.name() }

// Command is `tool.input.command` when it is a string.
func (t *Tool) Command() string {
	in, _ := t.vals["input"].(*jsonx.Object)
	if in == nil {
		return ""
	}
	s, _ := in.Val("command").(string)
	return s
}

// Input is `tool.input` when it is an object, else nil.
func (t *Tool) Input() *jsonx.Object { o, _ := t.vals["input"].(*jsonx.Object); return o }

// Summary is `tool.summary` when it is a string.
func (t *Tool) Summary() string { s, _ := t.vals["summary"].(string); return s }

// IsError is whether the call's result says it failed.
func (t *Tool) IsError() bool {
	switch v := t.vals["is_error"].(type) {
	case nil, undefT:
		return false
	case bool:
		return v
	default:
		return truthy(v)
	}
}

func orUndef(s string) any {
	if s == "" {
		return undef
	}
	return s
}

func imagesJS(imgs []Image) []any {
	out := make([]any, len(imgs))
	for i, im := range imgs {
		o := jsonx.NewRecord(3)
		o.Append("id", im.ID)
		o.Append("mediaType", im.MediaType)
		if im.Offset != 0 {
			o.Append("offset", float64(im.Offset))
		}
		out[i] = o
	}
	return out
}

// JS is the tool as JSON.stringify writes it.
func (t *Tool) JS() *jsonx.Object {
	o := jsonx.NewObject()
	for _, k := range t.keys {
		switch v := t.vals[k].(type) {
		case undefT:
		case []Image:
			o.Set(k, imagesJS(v))
		default:
			o.Set(k, v)
		}
	}
	return o
}

// ---- JS value access ---------------------------------------------------

// get is `v?.k` (and `v.k` on a value known not to be nullish) for a JSON
// value: only objects have the keys the TypeScript reads.
func get(v any, k string) any {
	if o, ok := v.(*jsonx.Object); ok && o != nil {
		return o.Val(k)
	}
	return nil
}

func is(v any, k, want string) bool { s, ok := get(v, k).(string); return ok && s == want }

// nz is `v ?? def` where the TypeScript then uses the value as a string.
func nz(v any, def string) string {
	if v == nil {
		return def
	}
	s, ok := v.(string)
	if !ok {
		return jsString(v)
	}
	return s
}

// orStr is `v || undefined` (or `v || fallback`) used as a string: "" for
// a falsy value.
func orStr(v any) string {
	if !jsonx.Truthy(v) {
		return ""
	}
	s, ok := v.(string)
	if !ok {
		return jsString(v)
	}
	return s
}

func isObj(v any) bool { return jsonx.IsJSObject(v) }

func parseJSONString(s string) (any, bool) {
	v, err := jsonx.Parse([]byte(s))
	return v, err == nil
}

const agyAsk = "ask_user_question"

// coalesce is `a ?? b ?? …`: the first that is neither undefined nor
// null, else the last as it is.
func coalesce(vals ...any) any {
	for _, v := range vals[:len(vals)-1] {
		if v != nil && v != any(undef) {
			return v
		}
	}
	return vals[len(vals)-1]
}

// setResult writes a call's result the way all three parsers do.
func setResult(tool *Tool, text string, images []Image, isError any) {
	tool.set("result", orUndef(truncate(text, 6000)))
	if len(images) > 0 {
		tool.set("result_images", images)
	} else {
		tool.set("result_images", undef)
	}
	tool.set("is_error", isError)
	tool.set("done", true)
}

// orFalsy is `v || undefined` for a value passed on as is.
func orFalsy(v any) any {
	if jsonx.Truthy(v) {
		return v
	}
	return undef
}

func truthy(v any) bool { return jsonx.Truthy(v) }

// blocksOf is `typeof c === 'string' ? [{type:'text', text:c}] : Array.isArray(c) ? c : []`.
func blocksOf(c any) []any {
	switch x := c.(type) {
	case string:
		return []any{obj("type", "text", "text", x)}
	case []any:
		return x
	}
	return nil
}

func join(parts []string, sep string) string { return strings.Join(parts, sep) }

// Only summaries explicitly published by the agent belong in the chat.
func (p *Decoder) thinkingSummary(id, tm string, block any) {
	if privateBlock(block) {
		return
	}
	summary := get(block, "summary")
	if summary == nil && is(block, "type", "thinking") {
		summary = coalesce(get(block, "summaryText"), get(block, "summary_text"))
	}
	text, _ := summary.(string)
	if list, ok := summary.([]any); ok {
		var parts []string
		for _, b := range list {
			if privateBlock(b) || (get(b, "type") != nil && !is(b, "type", "summary_text") && !is(b, "type", "text")) {
				continue
			}
			if part, ok := get(b, "text").(string); ok {
				parts = append(parts, part)
			}
		}
		text = join(parts, "\n\n")
	} else if is(block, "type", "thinking") && text == "" && (summary == true || get(block, "isSummary") == true || is(block, "thinkingType", "summary")) {
		text, _ = get(block, "thinking").(string)
	}
	if text = trim(text); text != "" {
		p.push(&Item{ID: id, Kind: "thinking", Time: tm, Text: truncate(text, 8000)})
	}
}

func privateBlock(b any) bool {
	return truthy(get(b, "redacted")) || truthy(get(b, "isRedacted")) || truthy(get(b, "hidden")) ||
		truthy(get(b, "private")) || truthy(get(b, "isPrivate")) || is(b, "visibility", "private")
}
