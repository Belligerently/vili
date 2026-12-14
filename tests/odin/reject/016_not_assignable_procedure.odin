// expect-error: not-assignable
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


get :: proc() -> i32 { return 1 }
other :: proc() -> i32 { return 2 }

main :: proc() {
	get = other
	printf("%d\n", get())
}
