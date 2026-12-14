// expect-error: undeclared
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	total: i32 = 0
	for i: i32 = 0; i < 10; i += 1 {
		total += i
	}
	printf("%d\n", totl)
}
