// Tests << and >> on i8 and u8 with runtime amounts 0, 1, bits-1, bits, bits+1 and much larger.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

sh_i8 :: proc(x: i8, n: u8) {
	printf("i8 %d <<%u = %d, >>%u = %d\n", x, n, x << n, n, x >> n)
}

sh_u8 :: proc(x: u8, n: u32) {
	printf("u8 %u <<%u = %u, >>%u = %u\n", x, n, x << n, n, x >> n)
}

main :: proc() {
	amounts: u8 = 0
	for i := 0; i < 7; i += 1 {
		n: u8
		switch i {
		case 0: n = 0
		case 1: n = 1
		case 2: n = 7
		case 3: n = 8
		case 4: n = 9
		case 5: n = 64
		case: n = 255
		}
		sh_i8(1, n)
		sh_i8(-1, n)
		sh_i8(-128, n)
		sh_i8(0x55, n)
		amounts += n
	}
	printf("amounts=%u\n", amounts)
	k: u32 = 0
	for k <= 10 {
		sh_u8(0xFF, k)
		sh_u8(0x81, k)
		k += 1
	}
	sh_u8(1, 32)
	sh_u8(1, 1000)
	// compound shift assignments
	x: i8 = -3
	s: u16 = 2
	x <<= s
	printf("x <<= 2 -> %d\n", x)
	x >>= s
	printf("x >>= 2 -> %d\n", x)
	s = 8
	x >>= s
	printf("x >>= 8 -> %d\n", x)
	y: u8 = 0xF0
	y >>= s
	printf("y >>= 8 -> %u\n", y)
}
