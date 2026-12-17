// expect-error: invalid-op
// M5.5 hardening (R-73): a duplicate boolean case in a tagged switch (upstream tests/issues 7421_tagged_duplicate).
package main

main :: proc() {
	value := false
	switch value {
	case false:
	case false:
	}
}
