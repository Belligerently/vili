// expect-error: undeclared
// M7: an unknown quaternion() component name (matches the official compiler's message and position).
package main

main :: proc() {
	q := quaternion(w = 1, x = 2, y = 3, v = 4)
	_ = q
}
