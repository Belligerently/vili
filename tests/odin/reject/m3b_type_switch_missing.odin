// expect-error: invalid-op
package main

U :: union { int, f32, bool }

main :: proc() {
	u: U = 1
	switch v in u {
	case int:
		_ = v
	case bool:
	}
}
