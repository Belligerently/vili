package main

// M5.5: `transmute` of integer and bit_set constants (stdlib survey).
import "core:fmt"
F :: enum u32 { A, B, C = 30, D = 31 }
Fs :: bit_set[F; u32]
M :: transmute(Fs)u32(0xc0000000)
N :: transmute(i8)u8(200)
P :: transmute(u16)i16(-1)
Q :: transmute(i64)u64(0xffff_ffff_ffff_fff0)
main :: proc() {
	m := M
	fmt.println(m, N, P, Q, .D in M, card(m))
	arr := [2]Fs{M, {.A}}
	fmt.println(arr)
	x: [N + 100]u8
	fmt.println(len(x))
}
