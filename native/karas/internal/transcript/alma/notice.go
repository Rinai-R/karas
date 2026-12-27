package alma

import (
	"regexp"
	"strconv"
	"strings"
)

// From Alma desktop-native/internal/herdr/models.go.
// NoticeEvent is a notice Claude Code writes about work it set going.
type NoticeEvent struct {
	Subject  string `json:"subject,omitempty"` // command | agent | monitor | task
	Name     string `json:"name,omitempty"`
	State    string `json:"state,omitempty"` // done | failed | waiting | stopped | other
	ExitCode *int   `json:"exitCode,omitempty"`
	Rest     string `json:"rest,omitempty"`
}

var (
	reNotice        = regexp.MustCompile(`(?i)^\s*(background command|background task|command|subagent|agent|monitor|task|workflow)\s+"([^"\n]+)"\s+([^\n]+?)\s*$`)
	reExitCode      = regexp.MustCompile(`(?i)exit code (-?\d+)`)
	reNoticeFailed  = regexp.MustCompile(`(?i)\b(fail|error|crash)`)
	reNoticeWaiting = regexp.MustCompile(`(?i)\bwaiting\b`)
	reNoticeStopped = regexp.MustCompile(`(?i)\b(stopped|killed|cancel+ed|interrupted|timed out)\b`)
	reNoticeDone    = regexp.MustCompile(`(?i)^(has )?(finished|completed|succeeded|done)\b`)
	noticeSubjects  = map[string]string{"background command": "command", "command": "command", "agent": "agent", "subagent": "agent", "monitor": "monitor", "task": "task", "background task": "task", "workflow": "task"}
)

// ParseNoticeEvent is noticeEvent.
func ParseNoticeEvent(text string) *NoticeEvent {
	m := reNotice.FindStringSubmatch(text)
	if m == nil {
		return nil
	}
	rest := strings.TrimSuffix(m[3], ".")
	ev := &NoticeEvent{Subject: noticeSubjects[strings.ToLower(m[1])], Name: strings.TrimSpace(m[2]), State: "other", Rest: rest}
	if c := reExitCode.FindStringSubmatch(rest); c != nil {
		n, _ := strconv.Atoi(c[1])
		ev.ExitCode = &n
		if n == 0 {
			ev.State = "done"
		} else {
			ev.State = "failed"
		}
	} else if reNoticeFailed.MatchString(rest) {
		ev.State = "failed"
	} else if reNoticeWaiting.MatchString(rest) {
		ev.State = "waiting"
	} else if reNoticeStopped.MatchString(rest) {
		ev.State = "stopped"
	} else if reNoticeDone.MatchString(rest) {
		ev.State = "done"
	}
	return ev
}
