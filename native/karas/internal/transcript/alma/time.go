package alma

import (
	"errors"
	"math"
	"strconv"
	"time"
)

var errOcTime = errors.New("Invalid time value")

// ocISO is iso(): new Date(ms).toISOString() for a finite number, else
// undefined; err when toISOString throws (beyond ±8.64e15 ms), which
// leaves the whole session unread, as the TypeScript's catch does.
func ocISO(v any) (any, error) {
	ms, ok := v.(float64)
	if !ok || math.IsInf(ms, 0) || math.IsNaN(ms) {
		return undef, nil
	}
	s, err := jsISOString(ms)
	if err != nil {
		return nil, err
	}
	return s, nil
}

// jsISOString is new Date(ms).toISOString(): it throws (err) for a time
// that is not finite or past ±8.64e15 ms; years past 9999 or before 0 are
// written with a sign and six digits.
func jsISOString(ms float64) (string, error) {
	if math.IsInf(ms, 0) || math.IsNaN(ms) || math.Abs(ms) > 8.64e15 {
		return "", errOcTime
	}
	t := time.UnixMilli(int64(math.Trunc(ms))).UTC()
	y := t.Year()
	var year string
	switch {
	case y >= 0 && y <= 9999:
		year = ocPad(y, 4)
	case y < 0:
		year = "-" + ocPad(-y, 6)
	default:
		year = "+" + ocPad(y, 6)
	}
	return year + t.Format("-01-02T15:04:05.000Z"), nil
}

func ocPad(n, w int) string {
	s := strconv.Itoa(n)
	for len(s) < w {
		s = "0" + s
	}
	return s
}
