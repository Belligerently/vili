package main

// M5.5: `intrinsics.ptr_offset`, `ptr_sub` and `mem_zero_volatile` (`core:mem`,
// `core:crypto`).
import "core:fmt"
import "base:intrinsics"
main :: proc() {
	a := [6]i32{1, 2, 3, 4, 5, 6}
	p := &a[1]
	q := intrinsics.ptr_offset(p, 3)
	m := ([^]i32)(&a[0])
	r := intrinsics.ptr_offset(m, i8(2))
	fmt.println(q^, r[0], intrinsics.ptr_sub(q, p), intrinsics.ptr_sub(p, q), intrinsics.ptr_offset(q, -4)^)
	buf := [8]u8{1, 2, 3, 4, 5, 6, 7, 8}
	intrinsics.mem_zero_volatile(&buf[2], 4)
	fmt.println(buf)
}
