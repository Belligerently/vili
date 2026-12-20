// expect-error: invalid-op
// M7.5: `#unroll for` over a slice needs a count, `#unroll(N)`.
package main

main :: proc() {
	s := []int{1, 2, 3}
	n := 0
	#unroll for v in s {
		n += v
	}
}
