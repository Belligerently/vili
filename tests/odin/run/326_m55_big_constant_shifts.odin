package main

// M5.5: constant shifts up to 1024 and products wider than any type fold exactly.

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

A :: (1 << 1024) >> 1020
B :: -(1 << 1000) >> 990
C :: ((1 << 1000) * (1 << 1000)) >> 1000 >> 990
D :: (((1 << 1000) * (1 << 1000)) ~ ((1 << 1000) * (1 << 1000))) + 5
E :: ((1 << 1024) - 1) & 0xffff

main :: proc() {
	printf("%lld %lld %lld %lld %lld\n", i64(A), i64(B), i64(C), i64(D), i64(E))
}
