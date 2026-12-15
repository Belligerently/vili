package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

T :: [1 << 59][16]u8

main :: proc() {
	printf("%lld\n", i64(size_of(T)))
}
