package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

T :: struct { a, b, c, d, e, f, g, h: [1 << 58]u64 }

main :: proc() {
	printf("%lld\n", i64(size_of(T)))
}
