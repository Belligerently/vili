// expect-error: invalid-op
// M7 array programming: '%%' on #simd integer vectors.
package main

Dir :: enum { N, E }
Flag :: enum { A, B }

main :: proc() {
	a: #simd[4]i32
	_ = a %% a
}
