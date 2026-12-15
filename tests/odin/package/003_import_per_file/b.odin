package main

foreign import libc "system:System"
foreign libc {
	puts :: proc "c" (s: cstring) -> i32 ---
}

twice :: proc(n: int) -> int { return n * 2 }
