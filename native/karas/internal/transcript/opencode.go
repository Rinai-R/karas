package transcript

import (
	"context"
	"database/sql"
	"errors"
	"net/url"
	"os"
	"path/filepath"
	"strings"

	"github.com/Rinai-R/karas/native/karas/internal/transcript/alma"
	_ "modernc.org/sqlite"
)

func openCode(file, cwd string, createdMS int64) (*Page, error) {
	st, err := os.Lstat(file)
	if errors.Is(err, os.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if !st.Mode().IsRegular() || st.Size() == 0 {
		return nil, nil
	}
	path := filepath.ToSlash(file)
	if !strings.HasPrefix(path, "/") {
		path = "/" + path
	}
	u := url.URL{Scheme: "file", Path: path, RawQuery: "mode=ro"}
	db, err := sql.Open("sqlite", u.String())
	if err != nil {
		return nil, err
	}
	defer db.Close()
	ctx := context.Background()
	conn, err := db.Conn(ctx)
	if err != nil {
		return nil, err
	}
	defer conn.Close()
	if _, err := conn.ExecContext(ctx, "PRAGMA busy_timeout = 200"); err != nil {
		return nil, err
	}
	// Each launch has a private OPENCODE_DB. Never import a child session.
	for _, table := range []string{"session_v2", "session"} {
		var id, directory string
		err = conn.QueryRowContext(ctx, `SELECT id, directory FROM `+table+` WHERE parent_id IS NULL AND time_created >= ? ORDER BY time_created DESC, id DESC LIMIT 1`, createdMS-1000).Scan(&id, &directory)
		if errors.Is(err, sql.ErrNoRows) || (err != nil && strings.Contains(err.Error(), "no such table: "+table)) {
			continue
		}
		if err != nil {
			return nil, err
		}
		if !sameDir(cwd, directory) {
			return nil, errors.New("OpenCode session workspace mismatch")
		}
		decoder := alma.NewDecoder(nil)
		if err := decoder.OpenCode(conn, id, table == "session_v2"); err != nil {
			return nil, err
		}
		var metadata alma.Metadata
		for _, it := range decoder.Items() {
			metadata.ObserveItem(it)
		}
		messages := snapshot(decoder)
		return &Page{Messages: messages, Session: id, End: int64(len(messages)), Meta: metadata.Snapshot()}, nil
	}
	return nil, nil
}
