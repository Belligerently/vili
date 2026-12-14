// Tests shifts with constant amounts, compound shift assignment at each width, and shift-built values.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

rotl32 :: proc(x: u32, n: u32) -> u32 {
	k := n & 31
	return (x << k) | (x >> ((32 - k) & 31)) if k != 0 else x
}

rotr8 :: proc(x: u8, n: u8) -> u8 {
	return (x >> n) | (x << (8 - n))
}

main :: proc() {
	a: i8 = 1
	b: u16 = 1
	c: i32 = 1
	d: u64 = 1
	for i := 0; i < 9; i += 1 {
		a <<= 1
		b <<= 2
		c <<= 4
		d <<= 8
		printf("%d %u %d %llu\n", a, b, c, d)
	}
	e: i64 = -0x7FFF_FFFF_FFFF_FFFF
	for i := 0; i < 5; i += 1 {
		e >>= 15
		printf("e=%lld\n", e)
	}
	// constant shift amounts on runtime values
	v: u32 = 0xABCD_1234
	printf("const: %x %x %x %x\n", v << 4, v >> 4, v << 31, v >> 31)
	w: i16 = -0x1000
	printf("const i16: %d %d\n", w >> 3, w << 3)
	for n: u32 = 0; n < 40; n += 7 {
		printf("rotl(%u)=%x ", n, rotl32(0x8000_0001, n))
	}
	printf("\n")
	for n: u8 = 1; n < 8; n += 2 {
		printf("rotr8(%u)=%x ", n, rotr8(0x96, n))
	}
	printf("\n")
	// byte assembly with shifts and |
	b0: u8 = 0x78
	b1: u8 = 0x56
	b2: u8 = 0x34
	b3: u8 = 0x12
	word := u32(b0) | u32(b1) << 8 | u32(b2) << 16 | u32(b3) << 24
	printf("word=%x\n", word)
	printf("bytes: %x %x %x %x\n", u8(word >> 24), u8(word >> 16), u8(word >> 8), u8(word))
}
