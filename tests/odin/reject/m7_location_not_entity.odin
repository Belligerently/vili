// expect-error: invalid-op
// M7: `#location` expects an entity name.
package main

main :: proc() {
	x := #location(1)
	_ = x
}
