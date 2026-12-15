// M3B: an out-of-range index traps after the output so far (the official runtime reports
// the error on stderr and traps; only stdout and the exit status are compared).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	fflush :: proc "c" (f: rawptr) -> i32 ---
}

idx :: proc(i: int) -> int { return i * 3 }

main :: proc() {
	a := [4]int{1, 2, 3, 4}
	s := a[:]
	printf("%d\n", s[idx(1)])
	fflush(nil)
	printf("%d\n", s[idx(2)])
	fflush(nil)
}
