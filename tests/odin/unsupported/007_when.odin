// expect-unsupported
// Uses a compile-time when statement.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


DEBUG :: true

main :: proc() {
	when DEBUG {
		printf("debug\n")
	} else {
		printf("release\n")
	}
}
