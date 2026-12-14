// Tests a non-zero exit status (42) chosen at runtime after computing and printing a result.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	exit   :: proc "c" (code: i32) ---
}

compute :: proc() -> i32 {
	s: i32 = 0
	for i: i32 = 1; i <= 8; i += 1 {
		s += i
	}
	return s + 6
}

main :: proc() {
	code := compute()
	printf("computed exit code %d\n", code)
	if code == 42 {
		exit(code)
	}
	printf("unexpected\n")
}
