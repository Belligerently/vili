// expect-error: type-mismatch
// M7 (found by difftest m7fuzz --invalid): two untyped operands of incompatible kinds are
// reported at the left operand, as upstream converts it to the right one's kind.
package main

main :: proc() {
	w := "a" * 2
	_ = w
}
