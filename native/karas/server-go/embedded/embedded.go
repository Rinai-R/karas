// Package embedded runs Alma's pure-Go server in-process on an ephemeral
// loopback port with lazy Node disabled/idle, powering Karas desktop with
// zero external sidecar binary and zero Node/Electron child process.
package embedded

import (
	"context"
	"fmt"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/yetone/alma/server-go/internal/gctune"
	"github.com/yetone/alma/server-go/internal/nodechild"
	"github.com/yetone/alma/server-go/internal/server"
)

// Instance is a running in-process pure-Go server bound to 127.0.0.1.
type Instance struct {
	BaseURL string
	Port    int

	cancel context.CancelFunc
	http   *http.Server
	done   chan struct{}
	once   sync.Once
}

// Start launches the in-process pure-Go server using dataDir for its SQLite
// state, herdr state, and settings, returning once /api/health answers 200.
func Start(parent context.Context, dataDir string) (*Instance, error) {
	if err := os.MkdirAll(dataDir, 0o700); err != nil {
		return nil, fmt.Errorf("karas embedded dataDir: %w", err)
	}
	ensureLocalBinInPath()
	gctune.Start()

	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return nil, fmt.Errorf("karas embedded listen: %w", err)
	}
	port := ln.Addr().(*net.TCPAddr).Port
	baseURL := "http://127.0.0.1:" + strconv.Itoa(port)

	// Force pure-Go Herdr runtime and lazy Node mode so Go serves all routes
	_ = os.Setenv("ALMA_GO_HERDR", "1")
	_ = os.Setenv("ALMA_GO_LAZY_NODE", "1")
	_ = os.Setenv("KARAS_SKIP_ALMA_SKILLS", "1")

	env := append([]string(nil), os.Environ()...)
	env = setEnv(env, "ALMA_PORT", strconv.Itoa(port))
	env = setEnv(env, "ALMA_DATA_DIR", dataDir)
	env = setEnv(env, "ALMA_GO_HERDR", "1")
	env = setEnv(env, "ALMA_GO_LAZY_NODE", "1")
	env = setEnv(env, "KARAS_SKIP_ALMA_SKILLS", "1")

	srv := server.New(server.Config{
		PublicPort:   port,
		Routes:       "all",
		DataDir:      dataDir,
		BuildVersion: "karas-native-0.2.0",
		Child: nodechild.Config{
			Lazy:       true,
			Disabled:   true,
			Env:        env,
			HealthPath: "/api/health",
		},
	})

	runCtx, cancel := context.WithCancel(parent)
	httpSrv := &http.Server{
		Handler:           srv,
		ReadHeaderTimeout: 30 * time.Second,
	}
	done := make(chan struct{})

	go func() {
		defer close(done)
		_ = srv.Run(runCtx)
	}()
	go func() {
		_ = httpSrv.Serve(ln)
	}()

	if err := waitHealthy(runCtx, baseURL+"/api/health", 6*time.Second); err != nil {
		cancel()
		_ = httpSrv.Close()
		return nil, err
	}

	return &Instance{
		BaseURL: baseURL,
		Port:    port,
		cancel:  cancel,
		http:    httpSrv,
		done:    done,
	}, nil
}

// Stop gracefully shuts down the in-process HTTP server and Herdr runtime.
func (i *Instance) Stop() {
	if i == nil {
		return
	}
	i.once.Do(func() {
		ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		defer cancel()
		_ = i.http.Shutdown(ctx)
		i.cancel()
		select {
		case <-i.done:
		case <-time.After(3 * time.Second):
		}
	})
}

func waitHealthy(ctx context.Context, url string, timeout time.Duration) error {
	deadline := time.Now().Add(timeout)
	client := &http.Client{Timeout: 500 * time.Millisecond}
	var lastErr error
	for time.Now().Before(deadline) {
		if ctx.Err() != nil {
			return ctx.Err()
		}
		req, _ := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
		resp, err := client.Do(req)
		if err == nil {
			_ = resp.Body.Close()
			if resp.StatusCode == http.StatusOK {
				return nil
			}
			lastErr = fmt.Errorf("health status %d", resp.StatusCode)
		} else {
			lastErr = err
		}
		time.Sleep(40 * time.Millisecond)
	}
	return fmt.Errorf("embedded server not ready: %v", lastErr)
}

func ensureLocalBinInPath() {
	home, err := os.UserHomeDir()
	if err != nil {
		return
	}
	cur := os.Getenv("PATH")
	extra := []string{
		filepath.Join(home, ".local", "bin"),
		"/opt/homebrew/bin",
		"/usr/local/bin",
	}
	var add []string
	for _, dir := range extra {
		if !strings.Contains(cur, dir) {
			if st, err := os.Stat(dir); err == nil && st.IsDir() {
				add = append(add, dir)
			}
		}
	}
	if len(add) > 0 {
		_ = os.Setenv("PATH", strings.Join(add, string(os.PathListSeparator))+string(os.PathListSeparator)+cur)
	}
}

func setEnv(env []string, key, value string) []string {
	prefix := key + "="
	out := make([]string, 0, len(env)+1)
	for _, kv := range env {
		if !strings.HasPrefix(kv, prefix) {
			out = append(out, kv)
		}
	}
	return append(out, prefix+value)
}
