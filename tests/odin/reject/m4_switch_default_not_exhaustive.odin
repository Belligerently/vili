// expect-error: invalid-op
// Upstream requires '#partial' for missing cases even when a default case exists.
package main
E :: enum { A, B, C }
U :: union { int, f32 }
main :: proc() {
	e: E
	switch e {
	case .A:
	case:
	}
	u: U
	switch v in u {
	case int:
	case:
	}
}
