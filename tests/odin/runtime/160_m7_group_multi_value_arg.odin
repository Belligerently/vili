// M7 (ols core:encoding/cbor err_conv): a procedure group call whose one argument is a call with several results, matched against polymorphic and plain members.
package main

import "core:fmt"

E1 :: enum { None, Bad }
E2 :: enum { None, Bad, Other }

conv_a :: proc(err: E1) -> E2 { return E2(err) }
conv_b :: proc(v: $T, err: E1) -> (T, E2) { return v, E2(err) }
conv_c :: proc(v: $T, v2: $T2, err: E1) -> (T, T2, E2) { return v, v2, E2(err) }
conv :: proc { conv_a, conv_b, conv_c }

two :: proc(x: int) -> (int, E1) { return x * 2, .None if x > 0 else .Bad }
three :: proc(x: int) -> (int, f32, E1) { return x, 0.5, .None }

use :: proc(x: int) -> (r: int, err: E2) {
	r = conv(two(x)) or_return
	a, b := conv(three(x)) or_return
	r += a + int(b)
	return
}

main :: proc() {
	fmt.println(use(4))
	fmt.println(use(-1))
}
