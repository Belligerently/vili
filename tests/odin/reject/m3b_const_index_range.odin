// expect-error: invalid-op
package main

main :: proc() {
	a: [4]int
	a[4] = 1
}
