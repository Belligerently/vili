package main

// M5.5: constants of endian-specific integer types and their conversions (stdlib
// survey).
import "core:fmt"
A :: u32be(0x545A6966)
B :: u64le(0x0BADF00D)
C :: i16be(-2)
D :: f32be(1.5)
E :: A
main :: proc() {
	a := A
	b: u64le = B
	bytes := transmute([4]u8)a
	fmt.println(a, b, C, D, E, bytes, transmute([2]u8)C, u32(A) + 1, A == 0x545A6966)
	arr := [2]u32be{A, 7}
	fmt.println(arr, transmute([8]u8)arr)
	fmt.printf("%x %v\n", A, size_of(A))
}
