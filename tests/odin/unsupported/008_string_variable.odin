// expect-unsupported
// Uses a string variable and len().
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	s := "hello"
	printf("%lld\n", len(s))
}
