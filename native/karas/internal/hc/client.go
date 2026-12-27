// Package hc talks to herdr-core through the local hc connect transport.
package hc

import (
	"context"
	"errors"
	"strings"
)

type Terminal struct {
	ID         string `json:"address"`
	PID        int
	Cwd        string
	Title      string
	Name       string
	Foreground struct {
		PID       int
		Name, Cwd string
		Argv      []string
	}
	State        string // live or finished
	Status       string // OSC 7501 word, empty when unreported
	Agent        string
	FirstMessage string // Reason an initial template message was not delivered.
	CreatedMS    int64  `json:"created_ms"`
	FinishedMS   int64  `json:"finished_ms"`
	ExitCode     *int   `json:"exit_code"`
	Labels       map[string]string
	Argv         []string
}

type terminalRecord struct {
	Terminal
	Template string
	Report   struct{ App, State string } `json:"status"`
	First    *struct {
		Sent   bool
		Reason string
	} `json:"first_message"`
}

func (r *terminalRecord) terminal() Terminal {
	t := r.Terminal
	t.Status = r.Report.State
	t.Agent = r.Report.App
	if t.Agent == "" {
		t.Agent = r.Template
	}
	if r.First != nil && !r.First.Sent {
		t.FirstMessage = r.First.Reason
		if t.FirstMessage == "" {
			t.FirstMessage = "unsent"
		}
	}
	return t
}

func (c *Client) List(ctx context.Context) ([]Terminal, error) {
	var result struct{ Terminals []terminalRecord }
	if err := c.call(ctx, "terminal.list", params{"all": true}, &result); err != nil {
		return nil, err
	}
	local := make([]Terminal, 0, len(result.Terminals))
	for i := range result.Terminals {
		record := &result.Terminals[i]
		if record.ID != "" && !strings.Contains(record.ID, "/") {
			local = append(local, record.terminal())
		}
	}
	return local, nil
}

func (c *Client) Run(ctx context.Context, cwd string, argv []string, labels map[string]string, env ...string) (Terminal, error) {
	p := params{"no_parent": true, "no_notify": true, "wait": false}
	if len(argv) != 0 {
		p["argv"] = argv
	}
	if cwd != "" {
		p["cwd"] = cwd
	}
	if len(labels) != 0 {
		p["labels"] = labels
	}
	if len(env) != 0 {
		overrides := make(map[string]string, len(env))
		for _, kv := range env {
			k, v, ok := strings.Cut(kv, "=")
			if !ok || k == "" {
				return Terminal{}, errors.New("hc: expected KEY=VALUE environment override")
			}
			overrides[k] = v
		}
		p["env"] = overrides
	}
	var result terminalRecord
	if err := c.call(ctx, "terminal.run", p, &result); err != nil {
		return Terminal{}, err
	}
	if result.ID == "" {
		return Terminal{}, errors.New("hc: terminal.run returned no address")
	}
	return result.terminal(), nil
}

func (c *Client) Kill(ctx context.Context, id string) error {
	return c.call(ctx, "terminal.kill", params{"terminal": id}, &struct{}{})
}

func (c *Client) Remove(ctx context.Context, id string) error {
	return c.call(ctx, "terminal.rm", params{"terminal": id}, &struct{}{})
}

func (c *Client) Send(ctx context.Context, id, text string) error {
	return c.call(ctx, "terminal.send", params{"terminal": id, "text": text}, &struct{}{})
}

func (c *Client) Keys(ctx context.Context, id string, keys []string) error {
	return c.call(ctx, "terminal.keys", params{"terminal": id, "keys": keys}, &struct{}{})
}

func (c *Client) Interrupt(ctx context.Context, id string) error {
	return c.call(ctx, "terminal.interrupt", params{"terminal": id}, &struct{}{})
}

func (c *Client) Read(ctx context.Context, id string, lines int) (string, error) {
	var result struct{ Text string }
	err := c.call(ctx, "terminal.read", params{"terminal": id, "lines": lines}, &result)
	return result.Text, err
}
