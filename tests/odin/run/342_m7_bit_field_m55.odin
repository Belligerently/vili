// A `bit_field` field write and read, valid Odin. This was unsupported/028 (M5.5 moved its
// original subject, `A, B :: 1, 2`, to runtime/100 and kept the file for `bit_field`, which
// Vili refused); M7 implements `bit_field` (runtime/173), so it moved to run/.
package main

foreign import libc "system:System"

foreign libc {
	exit :: proc "c" (code: i32) ---
}

Flags :: bit_field u8 {
	a: u8 | 3,
	b: bool | 1,
}

main :: proc() {
	f: Flags
	f.a = 5
	f.b = true
	exit(i32(f.a) * 10 + i32(f.b) + i32(transmute(u8)f))
}
