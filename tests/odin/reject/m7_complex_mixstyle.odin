// expect-error: invalid-op
// M7: quaternion() mixing w/x/y/z and real/imag names (matches the official compiler's message and position).
package main

main :: proc() {
	q := quaternion(w = 1, x = 2, jmag = 3, kmag = 4)
	_ = q
}
