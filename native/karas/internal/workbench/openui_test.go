package workbench

import (
	"io"
	"sync/atomic"
	"testing"

	"github.com/Rinai-R/karas/native/karas/internal/transcript"
)

func TestOpenUIConcurrentUnknownDelivery(t *testing.T) {
	var cards openUICards
	var writes atomic.Int32
	start := make(chan struct{})
	results := make(chan string, 2)
	for _, value := range []string{"desktop", "phone"} {
		text := `OpenUI {"type":"openui.submit","messageId":"pi:42:0","blockLine":3,"form":"plan","label":"Choose","values":{"option":"` + value + `"}}`
		action, ok := openUIResponse(text)
		if !ok {
			t.Fatal("rejected a valid response")
		}
		key := openUIKey{"pane", "session", 128, action}
		go func() {
			<-start
			result, _ := cards.once(key, func() (string, error) {
				writes.Add(1)
				return "submitted", io.ErrUnexpectedEOF
			})
			results <- result
		}()
	}
	close(start)
	if first, second := <-results, <-results; first != "unknown" || second != "unknown" || writes.Load() != 1 {
		t.Fatalf("lost acknowledgement produced %q and %q after %d writes", first, second, writes.Load())
	}
}

func TestOpenUISiblingFormsAndButtonChoice(t *testing.T) {
	const source = `root = Card("发布选择", [plan, memo, Button("Yes"), Button("No")])
plan = Form("next", [Input("team", "Team", true)], "Send team")
memo = Form("note", [Input("note", "Memo", true)], "Add memo")
`
	const prefix = `OpenUI {"type":"openui.submit","messageId":"pi:42","blockLine":1,`
	page := &transcript.Page{Messages: []transcript.Message{
		{Kind: "assistant", ID: "pi:42", Offset: 128, Text: "```openui\n" + source + "```"},
	}}
	var cards openUICards
	for _, step := range []struct{ body, want string }{
		{`"form":"next","label":"Send team","values":{"team":"Core"}}`, "submitted"},
		{`"form":"next","label":"Send team","values":{"team":"Web"}}`, "already_submitted"},
		{`"form":null,"label":"Yes","values":{}}`, "submitted"},
		{`"form":"note","label":"Add memo","values":{"note":"本周"}}`, "submitted"},
		{`"form":null,"label":"No","values":{}}`, "already_submitted"},
		{`"form":"note","label":"Add memo","values":{"note":"下周"}}`, "already_submitted"},
	} {
		text := prefix + step.body
		action, ok := openUIResponse(text)
		if !ok {
			t.Fatalf("invalid response %s", text)
		}
		key := openUIKey{"pane", "session", 128, action}
		// The transcript alone must agree with the in-memory guard after a restart.
		wantReplay := step.want
		if wantReplay == "submitted" {
			wantReplay = ""
		}
		if replay := key.check(t.Context(), page, source); replay != wantReplay {
			t.Fatalf("replay %s returned %q, expected %q", text, replay, wantReplay)
		}
		result, err := cards.once(key, func() (string, error) {
			page.Messages = append(page.Messages, transcript.Message{Kind: "user", Text: text})
			return "submitted", nil
		})
		if err != nil || result != step.want {
			t.Fatalf("live %s returned %q, %v, expected %s", text, result, err, step.want)
		}
	}
}
