// expect-error: invalid-op
// A struct containing itself by value has no finite layout.
package main

Node :: struct {
	next: Node,
	v: int,
}

main :: proc() {
	n: Node
	_ = n
}
