// expect-error: redeclared
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


helper :: proc() -> i32 { return 1 }
counter: i32 = 0
helper :: proc() -> i32 { return 2 }

main :: proc() {
	printf("%d %d\n", helper(), counter)
}
