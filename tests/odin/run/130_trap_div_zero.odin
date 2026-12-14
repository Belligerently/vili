// Tests that integer division by a runtime zero traps (SIGTRAP); output printed before the trap may be lost.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

get_zero :: proc() -> i32 { return 0 }

main :: proc() {
	printf("before division\n")
	a: i32 = 10
	b := get_zero()
	c := a / b
	printf("after division %d\n", c)
}
