// M3B minimal multi-file support: `foreign import` names are file-scoped, so each file
// imports the library under the same name.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	printf("%d\n", twice(21))
	puts("done")
}
