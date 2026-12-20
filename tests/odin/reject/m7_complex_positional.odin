// expect-error: invalid-op
// M7: quaternion() with positional arguments (matches the official compiler's message and position).
package main

main :: proc() {
	q := quaternion(1, 2, 3, 4)
	_ = q
}
