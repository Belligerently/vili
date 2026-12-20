// M7: #min_field_align and #max_field_align (core:sys/posix, core:sys/linux): layouts as official.
package main

import "core:fmt"

A :: struct #min_field_align(4) { a: u8, b: u8, c: u16, d: u64 }
B :: struct #max_field_align(4) { a: u8, b: u64, c: u16 }
C :: struct #min_field_align(2) #max_field_align(8) { a: u8, b: u8, c: [3]u8, d: u128 }
D :: struct #align(16) #min_field_align(8) { a: u8, b: u32 }
E :: struct #raw_union #min_field_align(8) { a: u8, b: u16 }

main :: proc() {
	fmt.println(size_of(A), align_of(A), offset_of(A, b), offset_of(A, c), offset_of(A, d))
	fmt.println(size_of(B), align_of(B), offset_of(B, b), offset_of(B, c))
	fmt.println(size_of(C), align_of(C), offset_of(C, b), offset_of(C, c), offset_of(C, d))
	fmt.println(size_of(D), align_of(D), offset_of(D, b), size_of(E), align_of(E))
	b := B{1, 0x1122334455667788, 7}
	x := b
	x.c += 1
	fmt.println(x, (cast([^]u8)&x)[4])
}
