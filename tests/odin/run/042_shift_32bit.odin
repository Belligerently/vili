// Tests << and >> on i32, u32 and rune with runtime amounts 0, 31, 32, 33, 63, 64, 255.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

amount :: proc(i: int) -> u32 {
	switch i {
	case 0: return 0
	case 1: return 1
	case 2: return 16
	case 3: return 31
	case 4: return 32
	case 5: return 33
	case 6: return 63
	case 7: return 64
	}
	return 255
}

main :: proc() {
	for i := 0; i < 9; i += 1 {
		n := amount(i)
		a: i32 = -1
		b: i32 = 0x4000_0001
		c: i32 = -2147483648
		d: u32 = 0xFFFF_FFFF
		e: u32 = 0x8000_0001
		printf("n=%u: %d %d | %d %d | %d %d | %u %u | %u %u\n", n,
			a << n, a >> n, b << n, b >> n, c << n, c >> n, d << n, d >> n, e << n, e >> n)
	}
	r: rune = 'A'
	sh: u8 = 3
	printf("rune: %d %d\n", r << sh, r >> sh)
	// arithmetic vs logical right shift of the same bits
	v: i32 = -100
	w := u32(v)
	for s: u32 = 0; s <= 32; s += 4 {
		printf("s=%u signed=%d unsigned=%u\n", s, v >> s, w >> s)
	}
	// shifts used to build masks
	for bits: u32 = 0; bits <= 33; bits += 11 {
		mask := (u32(1) << bits) - 1
		printf("mask(%u)=%x\n", bits, mask)
	}
}
