// Tests exit(0) after printing: libc exit flushes buffered stdout; code after exit never runs.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	exit   :: proc "c" (code: i32) ---
}

main :: proc() {
	for i := 0; i < 5; i += 1 {
		printf("line %lld\n", i)
	}
	printf("no trailing newline before exit")
	exit(0)
	printf("never printed\n")
}
