package embedded

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"
)

func TestEmbeddedServerStartsPureGoWithoutNode(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	inst, err := Start(ctx, t.TempDir())
	if err != nil {
		t.Fatalf("embedded.Start: %v", err)
	}
	defer inst.Stop()

	resp, err := http.Get(inst.BaseURL + "/api/health")
	if err != nil {
		t.Fatalf("GET /api/health: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("health status = %d", resp.StatusCode)
	}

	wsURL := strings.Replace(inst.BaseURL, "http://", "ws://", 1) + "/ws/herdr?client=desktop"
	dctx, dcancel := context.WithTimeout(ctx, 4*time.Second)
	defer dcancel()
	conn, _, err := websocket.Dial(dctx, wsURL, nil)
	if err != nil {
		t.Fatalf("dial /ws/herdr: %v", err)
	}
	defer conn.CloseNow()
	for i := 0; i < 6; i++ {
		_, data, err := conn.Read(dctx)
		if err != nil {
			break
		}
		var ev struct {
			Type     string `json:"type"`
			Snapshot *struct {
				Panes []map[string]any `json:"panes"`
			} `json:"snapshot"`
		}
		if json.Unmarshal(data, &ev) == nil && ev.Type == "snapshot" && ev.Snapshot != nil && len(ev.Snapshot.Panes) > 0 {
			for _, p := range ev.Snapshot.Panes {
				pid, _ := p["pane_id"].(string)
				if pid == "" {
					pid, _ = p["id"].(string)
				}
				t.Logf("pane=%v", p)
				cr, err := http.Get(inst.BaseURL + "/api/herdr/chat?pane=" + url.QueryEscape(pid))
				if err != nil {
					t.Fatalf("GET /api/herdr/chat: %v", err)
				}
				body, _ := io.ReadAll(cr.Body)
				cr.Body.Close()
				t.Logf("/api/herdr/chat(%s) status=%d len=%d prefix=%q", pid, cr.StatusCode, len(body), string(body[:min(len(body), 300)]))
			}
			break
		}
	}
}
