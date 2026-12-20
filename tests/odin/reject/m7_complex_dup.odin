// expect-error: redeclared
// M7: a quaternion() component named twice (matches the official compiler's message and position).
package main

main :: proc() {
	q := quaternion(w = 1, x = 2, y = 3, x = 4)
	_ = q
}
