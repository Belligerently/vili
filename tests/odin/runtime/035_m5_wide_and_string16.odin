package main

// M5 regressions: 128-bit integer bit intrinsics and `abs`, and `string16`/`cstring16`
// values: constants, indexing, slicing, length, conversions, globals.

import "base:runtime"
import "base:intrinsics"

p :: proc(i: int) { runtime.print_int(i); runtime.print_string(" ") }
nl :: proc() { runtime.print_string("\n") }

G16: string16 = "globé"

main :: proc() {
	x: i128 = -(i128(1) << 100) - 5
	u := u128(1) << 90 | 0xff
	p(int(intrinsics.count_ones(u))); p(int(intrinsics.count_leading_zeros(u)))
	p(int(intrinsics.count_trailing_zeros(u << 3))); p(int(abs(x) >> 98)); p(int(abs(x) & 0xffff))
	p(int(intrinsics.reverse_bits(u) >> 120)); p(int(intrinsics.byte_swap(u) >> 120))
	nl()

	s: string16 = "héllo \U0001F600"
	p(len(s)); p(int(s[1])); p(int(s[6])); p(int(s[7]))
	t := s[0:2]
	p(len(t)); p(int(t[1]))
	p(len(G16)); p(int(G16[4]))
	cs: cstring16 = "abc"
	back := string16(cs)
	p(len(back)); p(int(back[2]))
	nl()
}
