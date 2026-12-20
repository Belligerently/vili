// expect-error: invalid-op
// M7: a cycle between block constants declared out of order.
package main

main :: proc() {
	A :: B + 1
	B :: A * 2
	_ = A
}
