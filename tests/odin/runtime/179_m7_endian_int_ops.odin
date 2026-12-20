// M7: endian-specific integers in switch, ranges and bit intrinsics (computed on the stored bits at
// run time and on the value for constants, as upstream), and 128-bit min/max/clamp.
package main

import "core:fmt"
import "base:intrinsics"

Hdr :: struct { n: u16le, k: u16be, w: u64le, b: u32be }

main :: proc() {
	constants()
	h := Hdr{n = 3, k = 0x0102, w = 0xF0, b = 1 << 20}
	for i in 0..<h.n { fmt.print(i, "") }
	for i in h.k - 2 ..= h.k { fmt.print(i, "") }
	fmt.println()
	for v, i in u32be(5)..<u32be(8) { fmt.print(v, i, "") }
	fmt.println()
	switch h.k {
	case 1: fmt.println("one")
	case 0x0100..<0x0102: fmt.println("range")
	case 0x0102: fmt.println("exact")
	}
	switch h.n {
	case 0..=2: fmt.println("small")
	case: fmt.println("big", h.n)
	}
	fmt.println(intrinsics.count_trailing_zeros(h.w), intrinsics.count_leading_zeros(h.b), intrinsics.count_ones(h.k), intrinsics.count_zeros(h.n))
	fmt.println(intrinsics.reverse_bits(h.k), intrinsics.byte_swap(h.b), intrinsics.count_trailing_zeros(h.b))
	a, b, c: u128 = 1 << 100, 7, max(u128)
	d: i128 = -(1 << 90)
	fmt.println(min(a, b), max(a, b), min(a, b, c), max(c, a, b), min(d, 3), max(d, -5, i128(2)))
	fmt.println(clamp(a, b, c), clamp(b, a, c), clamp(c, b, a), clamp(d, -10, 10))
	bits: u8 = 60
	fmt.println(u8(min(intrinsics.count_trailing_zeros(a), u128(bits))))
	x := u128(12345)
	m := min(x, 100)
	fmt.println(m, min(u128(3), 9))
}

constants :: proc() {
	X :: u32be(1 << 20)
	fmt.println(intrinsics.count_leading_zeros(X), intrinsics.count_ones(u16be(0x0102)), intrinsics.byte_swap(X), intrinsics.reverse_bits(u16be(0x0102)), intrinsics.count_trailing_zeros(u64le(0xF0)))
	Y := intrinsics.count_leading_zeros(X)
	fmt.println(Y)
}
