// Tests << and >> on i16 and u16 with runtime amounts around 0, 15, 16, 17 and larger.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

sh_i16 :: proc(x: i16, n: u16) -> i16 {
	l := x << n
	r := x >> n
	printf("i16 %d: <<%u=%d >>%u=%d\n", x, n, l, n, r)
	return l ~ r
}

sh_u16 :: proc(x: u16, n: u64) -> u16 {
	l := x << n
	r := x >> n
	printf("u16 %u: <<%llu=%u >>%llu=%u\n", x, n, l, n, r)
	return l | r
}

main :: proc() {
	acc: i16 = 0
	uacc: u16 = 0
	for n in u16(0)..=u16(18) {
		acc ~= sh_i16(-32768, n)
		acc ~= sh_i16(0x1234, n)
		acc ~= sh_i16(-2, n)
	}
	printf("acc=%d\n", acc)
	for n: u64 = 0; n < 20; n += 3 {
		uacc += sh_u16(0x8001, n)
	}
	uacc += sh_u16(0xFFFF, 16)
	uacc += sh_u16(0xFFFF, 0xFFFF_FFFF_FFFF)
	printf("uacc=%u\n", uacc)
}
