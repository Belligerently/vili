// M5.5 (R-46): native paths that small programs never reach. Frames above 4 KiB, 64 KiB
// and 1 MiB (stack-pointer adjustments and frame offsets beyond the 12-bit immediate and
// the scaled load/store range), constants that need several move-wide instructions, and
// field offsets beyond the scaled immediate range.
package main

import "core:fmt"

Big :: struct {
	head: u8,
	pad:  [70000]u8,
	mid:  i64,
	pad2: [300000]u8,
	tail: i32,
}

frame_5k :: proc(n: int) -> int {
	a: [640]int
	for i in 0 ..< len(a) {a[i] = i * n}
	return a[0] + a[639] + a[320]
}

frame_70k :: proc(n: int) -> int {
	a: [9000]int
	b := n * 3
	for i in 0 ..< len(a) {a[i] = i ~ n}
	return a[8999] + a[4500] + b
}

frame_1m :: proc(n: int) -> (int, int) {
	a: [140000]int
	x := n + 1
	a[139999] = x
	a[70000] = x * 2
	s := 0
	for v in a[69990:70010] {s += v}
	return a[139999] + s, x
}

big_struct :: proc(b: ^Big) -> i64 {
	b.head = 7
	b.mid = 0x0123_4567_89ab_cdef
	b.tail = -123456789
	return i64(b.head) + b.mid + i64(b.tail)
}

immediates :: proc(x: u64) -> (u64, i64, u32, i64) {
	a := x + 0xdead_beef_cafe_f00d
	b := i64(x) - 9_223_372_036_854_775_807
	c := u32(x) ~ 0xffff_0001
	d := i64(x) * -4097 + 65537
	return a, b, c, d
}

main :: proc() {
	fmt.println(frame_5k(3))
	fmt.println(frame_70k(5))
	fmt.println(frame_1m(9))
	b := new(Big)
	defer free(b)
	fmt.println(big_struct(b), b.pad[69999], b.pad2[0], offset_of(Big, tail))
	fmt.println(immediates(12345))
	fmt.println(immediates(0xffff_ffff_ffff_ffff))
}
