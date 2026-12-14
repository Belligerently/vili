// Tests bit manipulation loops: popcount, bit reversal, leading/trailing zero counts, parity, at several widths.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

popcount64 :: proc(x: u64) -> u32 {
	c: u32 = 0
	v := x
	for v != 0 {
		c += u32(v & 1)
		v >>= 1
	}
	return c
}

popcount_swar :: proc(x: u32) -> u32 {
	v := x
	v = v - ((v >> 1) & 0x5555_5555)
	v = (v & 0x3333_3333) + ((v >> 2) & 0x3333_3333)
	v = (v + (v >> 4)) & 0x0F0F_0F0F
	return (v * 0x0101_0101) >> 24
}

reverse32 :: proc(x: u32) -> u32 {
	r: u32 = 0
	v := x
	for i := 0; i < 32; i += 1 {
		r = (r << 1) | (v & 1)
		v >>= 1
	}
	return r
}

reverse8 :: proc(x: u8) -> u8 {
	r: u8 = 0
	for i: u8 = 0; i < 8; i += 1 {
		if x & (1 << i) != 0 {
			r |= 1 << (7 - i)
		}
	}
	return r
}

clz64 :: proc(x: u64) -> u32 {
	if x == 0 { return 64 }
	n: u32 = 0
	v := x
	for v & 0x8000_0000_0000_0000 == 0 {
		n += 1
		v <<= 1
	}
	return n
}

ctz16 :: proc(x: u16) -> u32 {
	if x == 0 { return 16 }
	n: u32 = 0
	v := x
	for v & 1 == 0 {
		n += 1
		v >>= 1
	}
	return n
}

parity :: proc(x: i32) -> bool {
	v := u32(x)
	v ~= v >> 16
	v ~= v >> 8
	v ~= v >> 4
	v ~= v >> 2
	v ~= v >> 1
	return v & 1 == 1
}

main :: proc() {
	printf("popcount64: %u %u %u %u\n", popcount64(0), popcount64(0xFF), popcount64(0xFFFF_FFFF_FFFF_FFFF), popcount64(0x8000_0000_0000_0001))
	bad := 0
	for x: u32 = 0; x < 200000; x += 13 {
		if popcount_swar(x * 2654435761) != popcount64(u64(x * 2654435761)) { bad += 1 }
	}
	printf("swar mismatches=%lld\n", bad)
	printf("reverse32: %x %x %x\n", reverse32(1), reverse32(0x1234_5678), reverse32(0xF000_000F))
	printf("reverse8: %x %x %x\n", reverse8(1), reverse8(0x96), reverse8(0xF0))
	printf("clz64: %u %u %u %u\n", clz64(0), clz64(1), clz64(0x8000_0000_0000_0000), clz64(0x0000_FFFF_0000_0000))
	printf("ctz16: %u %u %u %u\n", ctz16(0), ctz16(1), ctz16(0x8000), ctz16(0x0A00))
	printf("parity: %d %d %d %d\n", parity(0), parity(1), parity(-1), parity(0x7FFF_FFFF))
	// gray code round trip
	ok := true
	for i: u32 = 0; i < 1024; i += 1 {
		g := i ~ (i >> 1)
		b := g
		for s: u32 = 1; s < 32; s <<= 1 {
			b ~= b >> s
		}
		if b != i { ok = false }
	}
	printf("gray ok=%d\n", ok)
}
