package alma

import (
	"context"
	"database/sql"
	"math"
	"strconv"
	"strings"
	"time"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma/jsonx"
)

// grokObj is the TypeScript's obj(): an object, else an empty one.
func grokObj(v any) *jsonx.Object {
	if o, ok := v.(*jsonx.Object); ok && o != nil {
		return o
	}
	return jsonx.NewObject()
}

// grokStr is str(): a string, else "".
func grokStr(v any) string {
	s, _ := v.(string)
	return s
}

type ocConn struct{ c *sql.Conn }

func (p *Decoder) OpenCode(conn *sql.Conn, id string, v2 bool) error {
	db := &ocConn{c: conn}
	emit := &ocEmit{decoder: p}
	if v2 {
		return ocV2(db, id, emit)
	}
	return ocV1(db, id, emit)
}

func (c *ocConn) hasTable(name string) (bool, error) {
	rows, err := c.c.QueryContext(context.Background(), "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", name)
	if err != nil {
		return false, err
	}
	defer rows.Close()
	found := rows.Next()
	return found, rows.Err()
}

// all is Statement.all(): every row, each column as better-sqlite3 gives
// it (nil, int64, float64, string, []byte).
func (c *ocConn) all(query string, args ...any) ([][]any, error) {
	rows, err := c.c.QueryContext(context.Background(), query, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	cols, err := rows.Columns()
	if err != nil {
		return nil, err
	}
	var out [][]any
	ptrs := make([]any, len(cols))
	for rows.Next() {
		vals := make([]any, len(cols))
		for i := range vals {
			ptrs[i] = &vals[i]
		}
		if err := rows.Scan(ptrs...); err != nil {
			return nil, err
		}
		out = append(out, vals)
	}
	return out, rows.Err()
}

// ocString is String(v) of a column's value, "" for NULL (the empty default
// the TypeScript gives the directory; ids are text columns).
func ocString(v any) string {
	switch x := v.(type) {
	case nil:
		return ""
	case string:
		return x
	case []byte:
		return jsonx.DecodeUTF8(x)
	case int64:
		return strconv.FormatInt(x, 10)
	case float64:
		return jsonx.FormatNumber(x)
	case time.Time:
		return x.Format(time.RFC3339Nano)
	}
	return ""
}

// ocParse is JSON.parse(column): NULL parses as null, a number as itself,
// text and blobs as their UTF-8; ok=false when it throws.
func ocParse(v any) (any, bool) {
	var text string
	switch x := v.(type) {
	case nil:
		return nil, true
	case int64:
		return float64(x), true
	case float64:
		if math.IsInf(x, 0) || math.IsNaN(x) {
			return nil, false // "Infinity"
		}
		return x, true
	case string:
		text = x
	case []byte:
		text = jsonx.DecodeUTF8(x)
	default:
		text = ocString(v)
	}
	p, err := jsonx.Parse([]byte(text))
	if err != nil {
		return nil, false
	}
	return p, true
}

// OpencodeTool is opencodeTool: an OpenCode tool call under the name and
// input of Claude Code's matching tool, which the clients know how to
// draw. Keys whose value is undefined are left out, as JSON.stringify
// leaves them.
func OpencodeTool(name string, a *jsonx.Object) (string, *jsonx.Object) {
	file := orDefault(orDefault(getU(a, "path"), getU(a, "filePath")), getU(a, "file_path"))
	or2 := func(x, y string, def any) any { return orDefault(orDefault(getU(a, x), getU(a, y)), def) }
	switch name {
	case "bash", "shell":
		return "Bash", obj("command", getU(a, "command"), "description", getU(a, "description"), "timeout", getU(a, "timeout"))
	case "read":
		return "Read", obj("file_path", file, "offset", getU(a, "offset"), "limit", getU(a, "limit"))
	case "write":
		return "Write", obj("file_path", file, "content", getU(a, "content"))
	case "edit":
		return "Edit", obj("file_path", file, "old_string", or2("oldString", "old_string", ""), "new_string", or2("newString", "new_string", ""), "replace_all", getU(a, "replaceAll"))
	case "multiedit":
		edits := []any{}
		if list, ok := get(a, "edits").([]any); ok {
			for _, e := range list {
				o := grokObj(e)
				edits = append(edits, obj(
					"old_string", orDefault(orDefault(getU(o, "oldString"), getU(o, "old_string")), ""),
					"new_string", orDefault(orDefault(getU(o, "newString"), getU(o, "new_string")), "")))
			}
		}
		return "MultiEdit", obj("file_path", file, "edits", edits)
	case "glob":
		return "Glob", obj("pattern", getU(a, "pattern"), "path", getU(a, "path"))
	case "grep":
		return "Grep", obj("pattern", getU(a, "pattern"), "path", getU(a, "path"), "glob", orDefault(getU(a, "include"), getU(a, "glob")))
	case "list", "ls":
		return "Bash", obj("command", jsonx.TrimJS("ls "+grokStr(get(a, "path"))))
	case "webfetch":
		return "WebFetch", obj("url", getU(a, "url"), "prompt", getU(a, "prompt"))
	case "websearch":
		return "WebSearch", obj("query", getU(a, "query"))
	case "todowrite":
		todos, ok := get(a, "todos").([]any)
		if !ok {
			todos = []any{}
		}
		return "TodoWrite", obj("todos", todos)
	case "task":
		return "Task", obj("description", getU(a, "description"), "prompt", getU(a, "prompt"), "subagent_type", orDefault(getU(a, "subagent_type"), getU(a, "subagentType")))
	case "skill":
		return "Skill", obj("skill", orDefault(getU(a, "name"), getU(a, "skill")))
	}
	return name, a
}

// ocToolOutput is toolOutput: OpenCode 2's content blocks, or OpenCode 1's
// output (else its error).
func ocToolOutput(state *jsonx.Object) string {
	if list, ok := get(state, "content").([]any); ok {
		var texts []string
		for _, c := range list {
			o := grokObj(c)
			if is(o, "type", "text") {
				texts = append(texts, grokStr(get(o, "text")))
			}
		}
		return strings.Join(texts, "\n")
	}
	if s := grokStr(get(state, "output")); s != "" {
		return s
	}
	return grokStr(get(state, "error"))
}

type ocEmit struct{ decoder *Decoder }

func (e *ocEmit) push(key string, head []any, at any, tail ...any) {
	row := obj(head...)
	row.Set("uuid", key)
	if _, missing := at.(undefT); !missing {
		row.Set("timestamp", at)
	}
	for i := 0; i < len(tail); i += 2 {
		if _, missing := tail[i+1].(undefT); !missing {
			row.Set(tail[i].(string), tail[i+1])
		}
	}
	e.decoder.Claude(row)
}

func (e *ocEmit) user(key string, at any, text string) {
	if jsonx.TrimJS(text) == "" {
		return
	}
	e.push(key, []any{"type", "user"}, at, "message", obj("role", "user", "content", text))
}

func (e *ocEmit) assistant(key string, at, model any, block *jsonx.Object) {
	e.push(key, []any{"type", "assistant"}, at, "message", obj("role", "assistant", "model", model, "content", []any{block}))
}

func (e *ocEmit) result(key string, at any, id, text string, failed bool) {
	block := obj("type", "tool_result", "tool_use_id", id, "content", text)
	if failed {
		block.Set("is_error", true)
	}
	e.push(key, []any{"type", "user"}, at, "message", obj("role", "user", "content", []any{block}))
}

func (e *ocEmit) error(key string, at any, text string) {
	if jsonx.TrimJS(text) == "" {
		return
	}
	e.push(key, []any{"type", "system", "subtype", "informational", "level", "error"}, at, "content", text)
}

// tool is one tool call: its use as soon as its input is whole, its result
// once it finished.
func (e *ocEmit) tool(key string, at, model any, id, name string, state *jsonx.Object, doneAt any) {
	status := grokStr(get(state, "status"))
	if id == "" || status == "pending" || status == "streaming" || status == "" {
		return
	}
	tname, input := OpencodeTool(name, grokObj(get(state, "input")))
	e.assistant(key+":use", at, model, obj("type", "tool_use", "id", id, "name", tname, "input", input))
	// A command that exited non-zero is a failed call, as Claude Code's Bash reads.
	exit, isNum := get(grokObj(get(state, "metadata")), "exit").(float64)
	failed := status == "error" || (isNum && exit != 0)
	if status == "completed" || status == "error" {
		e.result(key+":result", orDefault(doneAt, at), id, ocToolOutput(state), failed)
	}
}

func ocErrorText(v any) string {
	o := grokObj(v)
	if s := grokStr(get(grokObj(get(o, "data")), "message")); s != "" {
		return s
	}
	if s := grokStr(get(o, "message")); s != "" {
		return s
	}
	return grokStr(get(o, "name"))
}

func ocFileNames(files any) []string {
	list, ok := files.([]any)
	if !ok {
		return nil
	}
	var out []string
	for _, f := range list {
		o := grokObj(f)
		for _, k := range []string{"filename", "name", "path", "url"} {
			if s := grokStr(get(o, k)); s != "" {
				out = append(out, s)
				break
			}
		}
	}
	return out
}

func ocEnded(t, d *jsonx.Object) bool {
	_, done := get(t, "completed").(float64)
	return done || jsonx.Truthy(get(d, "error"))
}

// ocV2 is v2Lines: OpenCode 2's rows of a session, session_message and
// (OpenCode 2.4+ part_rows) session_part.
func ocV2(c *ocConn, id string, e *ocEmit) error {
	rows, err := c.all("SELECT id, type, data FROM (SELECT id, type, data, seq FROM session_message WHERE session_id = ? ORDER BY seq DESC LIMIT ?) ORDER BY seq", id, 2*Limit)
	if err != nil {
		return err
	}
	partsByMsg := map[string][]*jsonx.Object{}
	if hasParts, err := c.hasTable("session_part"); err == nil && hasParts {
		partRows, err := c.all("SELECT message_id, type, call_id, data FROM session_part WHERE session_id = ? AND message_id IN (SELECT id FROM session_message WHERE session_id = ? ORDER BY seq DESC LIMIT ?) ORDER BY message_id, ordinal", id, id, 2*Limit)
		if err != nil {
			return err
		}
		for _, pr := range partRows {
			parsed, ok := ocParse(pr[3])
			if !ok {
				continue
			}
			mid := ocString(pr[0])
			po := grokObj(parsed)
			if grokStr(get(po, "type")) == "" {
				if pt := ocString(pr[1]); pt != "" {
					po = po.Clone()
					po.Set("type", pt)
				}
			}
			if is(po, "type", "tool") && grokStr(get(po, "id")) == "" {
				if cid := ocString(pr[2]); cid != "" {
					po = po.Clone()
					po.Set("id", cid)
				}
			}
			partsByMsg[mid] = append(partsByMsg[mid], po)
		}
	}
	for _, r := range rows {
		parsed, ok := ocParse(r[2])
		if !ok {
			continue
		}
		rid := ocString(r[0])
		typ, _ := r[1].(string)
		d := grokObj(parsed)
		tm := grokObj(get(d, "time"))
		at, err := ocISO(get(tm, "created"))
		if err != nil {
			return err
		}
		if typ == "user" {
			var parts []string
			if s := grokStr(get(d, "text")); s != "" {
				parts = append(parts, s)
			}
			for _, f := range ocFileNames(get(d, "files")) {
				parts = append(parts, "["+f+"]")
			}
			e.user(rid, at, strings.Join(parts, "\n"))
			continue
		}
		if typ != "assistant" {
			continue
		}
		model := orUndef(grokStr(get(grokObj(get(d, "model")), "id")))
		var content []*jsonx.Object
		if pr := partsByMsg[rid]; len(pr) > 0 {
			content = append(content, pr...)
		}
		if list, ok := get(d, "content").([]any); ok {
			for _, x := range list {
				content = append(content, grokObj(x))
			}
		}
		ended := ocEnded(tm, d)
		for i, ci := range content {
			key := rid + ":" + strconv.Itoa(i)
			final := ended || i < len(content)-1
			ct := grokObj(get(ci, "time"))
			when, err := ocISO(get(ct, "created"))
			if err != nil {
				return err
			}
			when = orDefault(when, at)
			if truthy(get(ci, "ignored")) || truthy(get(ci, "synthetic")) {
				continue
			}
			switch t := get(ci, "type"); t {
			case "text":
				text := grokStr(get(ci, "text"))
				if !final || jsonx.TrimJS(text) == "" {
					continue
				}
				e.assistant(key, when, model, obj("type", "text", "text", text))
			case "tool":
				done, err := ocISO(get(ct, "completed"))
				if err != nil {
					return err
				}
				e.tool(key, when, model, grokStr(get(ci, "id")), grokStr(get(ci, "name")), grokObj(get(ci, "state")), done)
			}
		}
		if errv := get(d, "error"); jsonx.Truthy(errv) {
			done, err := ocISO(get(tm, "completed"))
			if err != nil {
				return err
			}
			e.error(rid+":error", orDefault(done, at), ocErrorText(errv))
		}
	}
	return nil
}

type ocPart struct {
	id string
	d  *jsonx.Object
}

// ocV1 is v1Lines: OpenCode 1's rows of a session, message and its parts.
func ocV1(c *ocConn, id string, e *ocEmit) error {
	messages, err := c.all("SELECT id, data FROM (SELECT id, data, time_created FROM message WHERE session_id = ? ORDER BY time_created DESC, id DESC LIMIT ?) ORDER BY time_created, id", id, 2*Limit)
	if err != nil {
		return err
	}
	parts, err := c.all("SELECT id, message_id, data FROM part WHERE session_id = ? AND message_id IN (SELECT id FROM message WHERE session_id = ? ORDER BY time_created DESC, id DESC LIMIT ?) ORDER BY id", id, id, 2*Limit)
	if err != nil {
		return err
	}
	byMessage := map[string][]ocPart{}
	for _, p := range parts {
		v, ok := ocParse(p[2])
		if !ok {
			continue
		}
		mid := ocString(p[1])
		key := "null" // String(null)
		if p[0] != nil {
			key = ocString(p[0])
		}
		byMessage[mid] = append(byMessage[mid], ocPart{id: key, d: grokObj(v)})
	}
	for _, m := range messages {
		parsed, ok := ocParse(m[1])
		if !ok {
			continue
		}
		mid := ocString(m[0])
		d := grokObj(parsed)
		tm := grokObj(get(d, "time"))
		at, err := ocISO(get(tm, "created"))
		if err != nil {
			return err
		}
		list := byMessage[mid]
		role, _ := get(d, "role").(string)
		if role == "user" {
			var texts []string
			var files []any
			for _, p := range list {
				if truthy(get(p.d, "synthetic")) || truthy(get(p.d, "ignored")) {
					continue
				}
				if is(p.d, "type", "text") {
					texts = append(texts, grokStr(get(p.d, "text")))
				}
				if is(p.d, "type", "file") {
					files = append(files, p.d)
				}
			}
			for _, f := range ocFileNames(files) {
				texts = append(texts, "["+f+"]")
			}
			e.user(mid, at, strings.Join(texts, "\n"))
			continue
		}
		if role != "assistant" {
			continue
		}
		model := orUndef(grokStr(get(d, "modelID")))
		ended := ocEnded(tm, d)
		for i, p := range list {
			final := ended || i < len(list)-1
			pt := grokObj(get(p.d, "time"))
			when, err := ocISO(get(pt, "start"))
			if err != nil {
				return err
			}
			when = orDefault(when, at)
			if truthy(get(p.d, "ignored")) {
				continue
			}
			switch t := get(p.d, "type"); t {
			case "compaction":
				e.decoder.push(&Item{ID: p.id, Kind: "notice", Text: "Context compacted"})
			case "text":
				text := grokStr(get(p.d, "text"))
				if !final || jsonx.TrimJS(text) == "" || jsonx.Truthy(get(p.d, "synthetic")) {
					continue
				}
				e.assistant(p.id, when, model, obj("type", "text", "text", text))
			case "tool":
				state := grokObj(get(p.d, "state"))
				done, err := ocISO(get(grokObj(get(state, "time")), "end"))
				if err != nil {
					return err
				}
				e.tool(p.id, when, model, grokStr(get(p.d, "callID")), grokStr(get(p.d, "tool")), state, done)
			}
		}
		if errv := get(d, "error"); jsonx.Truthy(errv) {
			done, err := ocISO(get(tm, "completed"))
			if err != nil {
				return err
			}
			e.error(mid+":error", orDefault(done, at), ocErrorText(errv))
		}
	}
	return nil
}
