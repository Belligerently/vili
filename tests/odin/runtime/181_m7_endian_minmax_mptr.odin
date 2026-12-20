// M7: shifts and min/max/clamp of endian-specific integers; slicing and indexing through a
// pointer to a multi-pointer (core:image/bmp, core:compress/deflate).
package main

import "core:fmt"

copy8 :: proc(destination, source: ^[^]u8) {
	destination[0] = source[0]
	destination^ = destination[1:]
	source^ = source[1:]
}

main :: proc() {
	extra()
	bpp: u16le = 4
	used: u32le = 0
	colors := min(256, 1 << bpp if used == 0 else used)
	b: u32be = 3
	x: u32be = 1 << b
	y: u16le = 1 << bpp | 3
	fmt.println(colors, x, y, transmute([4]u8)x)
	src := [4]u8{1, 2, 3, 4}
	dst: [4]u8
	s, d := ([^]u8)(&src[0]), ([^]u8)(&dst[0])
	for _ in 0..<3 { copy8(&d, &s) }
	p := &s
	fmt.println(dst, s[0], p[0:1])
}

extra :: proc() {
	a, b, c: u16be = 300, 5, 1000
	d: i32be = -7
	fmt.println(min(a, b), max(a, b, c), clamp(c, b, a), min(d, 3), max(d, -9), clamp(i32be(50), d, i32be(9)))
}
