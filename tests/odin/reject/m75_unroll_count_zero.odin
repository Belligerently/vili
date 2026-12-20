// expect-error: invalid-op
// M7.5: the count of `#unroll(N)` is at least 1.
package main

main :: proc() {
	s := []int{1, 2, 3}
	n := 0
	#unroll(0) for v in s {
		n += v
	}
}
