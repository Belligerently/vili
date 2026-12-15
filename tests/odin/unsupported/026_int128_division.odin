// expect-unsupported
// 128-bit division and remainder (upstream calls compiler-rt style helpers).
package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

main :: proc() {
	a: u128 = 1 << 100
	b: u128 = 3
	printf("%llu\n", u64(a / b))
}
