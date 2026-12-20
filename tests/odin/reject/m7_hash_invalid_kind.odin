// expect-error: invalid-op
// M7: an unknown hash kind.
package main

main :: proc() {
	x := #hash("abc", "sha256")
	_ = x
}
