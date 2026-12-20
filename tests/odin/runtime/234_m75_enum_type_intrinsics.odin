// M7.5: intrinsics.type_enum_is_contiguous and type_core_type (both reached by
// core:math/rand `choice_enum`, so by the upstream tests/core/compress package), and
// type_elem_type (core:math/linalg). Upstream
// sorts the values and requires each to equal the one before it or exceed it by one;
// `type_core_type` goes through names, enum bases as written and bit_field backings.
package main

import "base:intrinsics"
import "base:runtime"

Plain :: enum { A, B, C }
Gap :: enum { A = 1, B = 5 }
Dup :: enum { A = 3, B = 3, C = 4 }
Unsorted :: enum i8 { A = 2, B = 0, C = 1 }
Neg :: enum i64 { A = -2, B = -1, C = 0 }
Single :: enum u8 { Only = 200 }
Wide :: enum u64 { A = 0xFFFF_FFFF_FFFF_FFFE, B = 0xFFFF_FFFF_FFFF_FFFF }
Named :: distinct Gap
Big :: enum u16be { A, B }
BF :: bit_field u32 { a: u8 | 4 }
Again :: distinct BF
Id :: distinct i32

contiguous :: proc($T: typeid) -> bool where intrinsics.type_is_enum(T) {
	return intrinsics.type_enum_is_contiguous(T)
}

main :: proc() {
	#assert(intrinsics.type_enum_is_contiguous(Plain))
	#assert(!intrinsics.type_enum_is_contiguous(Gap))
	r := [?]bool{
		contiguous(Plain), contiguous(Gap), contiguous(Dup), contiguous(Unsorted),
		contiguous(Neg), contiguous(Single), contiguous(Wide), contiguous(Named),
	}
	for b in r {
		runtime.print_string(b ? "1" : "0")
	}
	runtime.print_string(" ")
	c := [?]bool{
		intrinsics.type_is_unsigned(intrinsics.type_core_type(Single)),
		intrinsics.type_is_unsigned(intrinsics.type_core_type(Neg)),
		size_of(intrinsics.type_core_type(Neg)) == 8,
		intrinsics.type_is_endian_big(intrinsics.type_core_type(Big)),
		intrinsics.type_core_type(Big) == u16be,
		intrinsics.type_core_type(Again) == u32,
		intrinsics.type_core_type(Id) == i32,
		intrinsics.type_core_type(Named) == int,
		intrinsics.type_core_type(f32) == f32,
		intrinsics.type_core_type([2]Plain) == [2]Plain,
	}
	for b in c {
		runtime.print_string(b ? "1" : "0")
	}
	runtime.print_string(" ")
	Vec :: distinct [3]f32
	d := [?]bool{
		intrinsics.type_elem_type(Vec) == f32,
		intrinsics.type_elem_type([]Plain) == Plain,
		intrinsics.type_elem_type(^Big) == Big,
		intrinsics.type_elem_type([dynamic]i8) == i8,
		intrinsics.type_elem_type([dynamic; 4]u16) == u16,
		intrinsics.type_elem_type([Plain]f64) == f64,
		intrinsics.type_elem_type(#simd[4]u32) == u32,
		intrinsics.type_elem_type(complex64) == f32,
		intrinsics.type_elem_type(quaternion256) == f64,
		intrinsics.type_elem_type(complex32) == f16,
		intrinsics.type_elem_type(int) == int,
		intrinsics.type_elem_type(map[int]u8) == map[int]u8,
		intrinsics.type_elem_type([^]rune) == [^]rune,
		size_of(intrinsics.type_elem_type([4][2]u8)) == 2,
	}
	for b in d {
		runtime.print_string(b ? "1" : "0")
	}
	runtime.print_string("\n")
}
