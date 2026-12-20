// expect-error: redeclared
// M7 accepted-invalid: foreign declarations of one link name with dissimilar signatures
// (upstream signature_parameter_similar_enough).
package main

H :: struct #raw_union { a: u16 }
U :: struct #raw_union { val: i32, p: rawptr }
S1 :: struct { a: i32, b: i32 }
S2 :: struct { a: u32, b: f32 }

foreign import libc "system:System"
foreign libc {
	f1 :: proc "c" (fmt: cstring, #c_vararg args: ..H) ---
	@(link_name = "f1") f2 :: proc "c" (fmt: cstring, #c_vararg args: ..U) ---
}

main :: proc() {
}
