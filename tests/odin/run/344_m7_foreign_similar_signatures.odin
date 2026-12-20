// M7 wrong rejection: foreign declarations of one link name whose parameters are integers of
// the same size (an endian-specific one included), a bit_set and its underlying integer, an
// enum and its base, or `cstring` and `[^]u8`, are similar enough upstream and share one symbol.
package main

foreign import libc "system:System"

E :: enum i32 { A = 10 }

foreign libc {
	exit :: proc "c" (code: i32) ---
	putchar :: proc "c" (c: i32) -> i32 ---
	@(link_name = "putchar") putchar_le :: proc "c" (c: i32le) -> i32le ---
	@(link_name = "putchar") putchar_e :: proc "c" (c: E) -> E ---
	strlen :: proc "c" (s: cstring) -> uint ---
	@(link_name = "strlen") strlen_m :: proc "c" (s: [^]u8) -> uint ---
}

main :: proc() {
	a := putchar(72)
	b := putchar_le(105)
	c := putchar_e(E.A)
	s := "hello"
	n := strlen("hi") + strlen_m(raw_data(s))
	exit((a + i32(b) + i32(c)) % 100 + i32(n))
}
