package main

foreign libc {
	puts :: proc "c" (s: cstring) -> i32 ---
}
