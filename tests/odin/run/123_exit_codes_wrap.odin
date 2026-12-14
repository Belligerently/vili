// Tests that exit status is the low 8 bits of the exit argument (exit(300) -> 44) and puts output is flushed.
package main

foreign import libc "system:System"
foreign libc {
	puts :: proc "c" (s: cstring) -> i32 ---
	exit :: proc "c" (code: i32) ---
}

main :: proc() {
	puts("about to exit with 300")
	code: i32 = 0
	for i := 0; i < 300; i += 1 {
		code += 1
	}
	exit(code)
}
