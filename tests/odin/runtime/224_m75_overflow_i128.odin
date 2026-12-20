// M7.5: overflow_add/sub/mul of 128-bit integers ended in an internal error (found by
// tests/core/runtime). Checked against official over a grid of edge values.
package main

import "base:intrinsics"
import "core:fmt"

main :: proc() {
	is := [?]i128{0, 1, -1, 2, -2, 3, max(i128), min(i128), max(i128) / 2, min(i128) / 2, i128(1) << 63, i128(1) << 64, -(i128(1) << 64), i128(1) << 100, 0x1234_5678_9abc_def0_1234, -7}
	us := [?]u128{0, 1, 2, 3, max(u128), max(u128) / 2, u128(1) << 63, u128(1) << 64, u128(1) << 100, 0xffff_ffff_ffff_ffff, 0x1_0000_0000_0000_0001}
	h: u64 = 1469598103934665603
	mix :: proc(h: ^u64, v: u128, o: bool) {
		h^ = (h^ ~ u64(v)) * 1099511628211
		h^ = (h^ ~ u64(v >> 64)) * 1099511628211
		h^ = (h^ ~ u64(o)) * 1099511628211
	}
	no := 0
	for a in is {
		for b in is {
			r1, o1 := intrinsics.overflow_add(a, b)
			r2, o2 := intrinsics.overflow_sub(a, b)
			r3, o3 := intrinsics.overflow_mul(a, b)
			mix(&h, u128(r1), o1); mix(&h, u128(r2), o2); mix(&h, u128(r3), o3)
			no += int(o1) + int(o2) + int(o3)
		}
	}
	for a in us {
		for b in us {
			r1, o1 := intrinsics.overflow_add(a, b)
			r2, o2 := intrinsics.overflow_sub(a, b)
			r3, o3 := intrinsics.overflow_mul(a, b)
			mix(&h, r1, o1); mix(&h, r2, o2); mix(&h, r3, o3)
			no += int(o1) + int(o2) + int(o3)
		}
	}
	fmt.println(h, no)
	p, o := intrinsics.overflow_mul(min(i128), i128(-1))
	q, o2 := intrinsics.overflow_mul(i128(1) << 63, -(i128(1) << 64))
	fmt.println(p, o, q, o2)
}
