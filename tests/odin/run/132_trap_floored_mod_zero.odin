// Tests that floored remainder %% by a runtime zero (i8) traps with SIGTRAP.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

divisor :: proc(n: i8) -> i8 { return n - 3 }

main :: proc() {
	a: i8 = -7
	for n: i8 = 6; n >= 0; n -= 1 {
		r := a %% divisor(n)
		printf("n=%d r=%d\n", n, r)
	}
}
