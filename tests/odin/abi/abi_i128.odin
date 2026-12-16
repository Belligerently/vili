// M5: 128-bit integers across the Darwin arm64 C ABI, in both directions: a pair starting
// in an odd register (Darwin does no even-pair rounding), in x6/x7, on the stack after x7 is
// skipped, several in a row, results, and 16-byte-aligned and indirect structs.
package main

foreign import libc "system:System"
foreign import abi "abi_i128.o"

foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

W128 :: struct { v: i128 }
P128 :: struct { a: i64, b: u128 }

foreign abi {
	c_first :: proc "c" (a: i128, k: i64) -> i128 ---
	c_odd :: proc "c" (k: i64, a: i128) -> i128 ---
	c_x6 :: proc "c" (a0, a1, a2, a3, a4, a5: i64, b: u128) -> u128 ---
	c_stack :: proc "c" (a0, a1, a2, a3, a4, a5, a6: i64, b: i128, after: i64) -> i128 ---
	c_pairs :: proc "c" (k: i64, a, b, c, d: u128) -> u128 ---
	c_wrap :: proc "c" (k: i64, w: W128) -> W128 ---
	c_p128 :: proc "c" (p: P128) -> P128 ---
	c_drive :: proc "c" () ---
}

show :: proc(tag: cstring, v: u128) {
	printf("O: %s %016llx %016llx\n", tag, u64(v >> 64), u64(v))
}

@(export)
odin_odd :: proc "c" (k: i64, a: i128) -> i128 {
	return a + i128(k)
}

@(export)
odin_stack :: proc "c" (a0, a1, a2, a3, a4, a5, a6: i64, b: u128, after: i64) -> u128 {
	return b + u128(a0 + a1 + a2 + a3 + a4 + a5 + a6) * u128(after)
}

@(export)
odin_pairs :: proc "c" (k: i64, a, b, c: i128) -> i128 {
	return (a ~ b) + c * i128(k)
}

main :: proc() {
	big: i128 = (i128(0x0123_4567_89ab_cdef) << 64) | i128(0x7edc_ba98_7654_3210)
	neg := -big
	show("first", u128(c_first(big, 3)))
	show("odd", u128(c_odd(-5, neg)))
	show("x6", c_x6(1, 2, 3, 4, 5, 6, u128(big)))
	show("stack", u128(c_stack(1, 2, 3, 4, 5, 6, 7, neg, 99)))
	show("pairs", c_pairs(9, u128(big), u128(neg), u128(big) << 7, ~u128(0)))
	w := c_wrap(4, W128{big >> 1})
	show("wrap", u128(w.v))
	p := c_p128(P128{41, ~u128(0) - 5})
	printf("O: p128 %lld\n", p.a)
	show("p128", p.b)
	c_drive()
}
