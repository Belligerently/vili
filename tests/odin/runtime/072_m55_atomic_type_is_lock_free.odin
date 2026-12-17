package main

// M5.5: `intrinsics.atomic_type_is_lock_free` on arm64 (stdlib survey).
import "core:fmt"
import "base:intrinsics"
S3 :: struct { a, b, c: u8 }
S8 :: struct { a: u64 }
S32 :: struct { a, b, c, d: u64 }
E :: enum u16 { A }
B :: bit_set[0..<40]
main :: proc() {
	fmt.println(intrinsics.atomic_type_is_lock_free(u64), intrinsics.atomic_type_is_lock_free(u128),
		intrinsics.atomic_type_is_lock_free(S3), intrinsics.atomic_type_is_lock_free(S8),
		intrinsics.atomic_type_is_lock_free(S32), intrinsics.atomic_type_is_lock_free(E),
		intrinsics.atomic_type_is_lock_free(B), intrinsics.atomic_type_is_lock_free(rawptr),
		intrinsics.atomic_type_is_lock_free(string), intrinsics.atomic_type_is_lock_free(complex128),
		intrinsics.atomic_type_is_lock_free([3]u8), intrinsics.atomic_type_is_lock_free(f16),
		intrinsics.atomic_type_is_lock_free(u32be), intrinsics.atomic_type_is_lock_free(b8))
}
