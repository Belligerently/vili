// M6 paired kernel: 64-bit integer arithmetic (xorshift, multiply, wrapping add).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

N :: 40_000_000

main :: proc() {
	x := seed_v * 88172645463325252
	acc: u64 = 0
	for i in 0 ..< u64(N) {
		x ~= x << 13
		x ~= x >> 7
		x ~= x << 17
		acc += (x * 0x9E3779B97F4A7C15) ~ (acc >> 29) + i
	}
	printf("%llu\n", acc)
}
