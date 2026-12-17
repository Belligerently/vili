// expect-error: invalid-op
// M5.5: a constant shift amount above upstream's MAX_BIG_INT_SHIFT (1024) is an error
// (Vili accepted amounts up to 65,536).
package main
main :: proc() {
	x: u64 = 3
	y := x << 2000
	_ = y
}
