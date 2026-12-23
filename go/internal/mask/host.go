package mask

import (
	"strings"
	"unicode"
)

// Host returns the host of an outgoing request, which is all that is sent of its address. Between two dots, a
// number or a token names an account: it becomes "*". An IP address or the region of a provider ("eu-west-3")
// stays readable.
func Host(host string) string {
	name, port, hasPort := strings.Cut(host, ":")
	labels := strings.Split(name, ".")
	for i, label := range labels {
		if namesAnAccount(label) {
			labels[i] = "*"
		}
	}
	name = strings.Join(labels, ".")
	if hasPort {
		return name + ":" + port
	}

	return name
}

func namesAnAccount(label string) bool {
	digits, row, longest := 0, 0, 0
	for _, r := range label {
		if !unicode.IsDigit(r) {
			row = 0
			continue
		}
		digits++
		row++
		longest = max(longest, row)
	}

	return longest >= 5 || len(label) >= 16 && digits >= 4
}
