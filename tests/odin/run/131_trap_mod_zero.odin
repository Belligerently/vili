// Tests that unsigned remainder % by a runtime zero (u64) traps with SIGTRAP after some work.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	d: u64 = 5
	x: u64 = 1000
	for d < 6 {
		printf("x %% d = %llu\n", x % d)
		d -= 1
	}
	printf("unreachable\n")
}
