// expect-error: type-mismatch
package main

U :: union { int, bool }

main :: proc() {
	u: U
	u = 1.5
}
