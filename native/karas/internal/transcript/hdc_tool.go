// Adapted from yetone/alma desktop-native/internal/app at 236bf2a3. See LICENSE.alma.
package transcript

import (
	"strings"
)

// hdc_ask.go
// hdcAskAnswers reads Claude Code's answer to its questions back out of the
// text the call got: `"<question>"="<answer>"`, with a preview or notes
// after some, joined by ", " inside one of a few sentences ("Your questions
// have been answered: … . You can now continue …").
func hdcAskAnswers(result string, questions []string) map[string]string {
	out := map[string]string{}
	at := 0
	for i, q := range questions {
		key := `"` + q + `"="`
		j := strings.Index(result[at:], key)
		if j < 0 {
			continue
		}
		start := at + j + len(key)
		rest := result[start:]
		end := -1
		take := func(sep string) {
			if k := strings.Index(rest, sep); k >= 0 && (end < 0 || k < end) {
				end = k
			}
		}
		take(`" selected preview:`)
		take(`" notes: `)
		for _, next := range questions[i+1:] {
			take(`", "` + next + `"=`)
		}
		for _, tail := range []string{`". You can now continue`, `". Read the answers`, `". They also wrote`, `". Call `} {
			take(tail)
		}
		if end < 0 {
			end = strings.LastIndex(rest, `"`)
		}
		if end < 0 {
			continue
		}
		out[q] = rest[:end]
		at = start + end
	}
	return out
}

// messages_tool.go
type msgDiffLine struct {
	Op   string `json:"op"` // ' ', '-', '+'
	Old  int    `json:"old,omitempty"`
	New  int    `json:"new,omitempty"`
	Text string `json:"text"`
}

// msgLineDiff is a line LCS diff, old and new lines numbered apart.
func msgLineDiff(a, b string) []msgDiffLine {
	var x, y []string
	if a != "" {
		x = strings.Split(a, "\n")
	}
	if b != "" {
		y = strings.Split(b, "\n")
	}
	n, m := len(x), len(y)
	if n*m > 4_000_000 {
		// Too big to align: all out, all in.
		var out []msgDiffLine
		for i, s := range x {
			out = append(out, msgDiffLine{Op: "-", Old: i + 1, Text: s})
		}
		for j, s := range y {
			out = append(out, msgDiffLine{Op: "+", New: j + 1, Text: s})
		}
		return out
	}
	t := make([][]int32, n+1)
	for i := range t {
		t[i] = make([]int32, m+1)
	}
	for i := n - 1; i >= 0; i-- {
		for j := m - 1; j >= 0; j-- {
			if x[i] == y[j] {
				t[i][j] = t[i+1][j+1] + 1
			} else {
				t[i][j] = max(t[i+1][j], t[i][j+1])
			}
		}
	}
	var out []msgDiffLine
	i, j := 0, 0
	for i < n || j < m {
		switch {
		case i < n && j < m && x[i] == y[j]:
			out = append(out, msgDiffLine{Op: " ", Old: i + 1, New: j + 1, Text: x[i]})
			i++
			j++
		case j < m && (i == n || t[i][j+1] > t[i+1][j]):
			out = append(out, msgDiffLine{Op: "+", New: j + 1, Text: y[j]})
			j++
		default:
			out = append(out, msgDiffLine{Op: "-", Old: i + 1, Text: x[i]})
			i++
		}
	}
	return out
}
