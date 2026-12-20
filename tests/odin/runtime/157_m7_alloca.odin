// vili-backends: native, native-baseline
// M7 (ols core:encoding/cbor): intrinsics.alloca: stack memory live until the procedure returns, run-time sizes, a 64-byte alignment, calls with stack arguments after it, recursion, 50 allocations in a loop. The Cranelift backend refuses it (difftest checks the refusal); no stack probe, as upstream.
package main

import "core:fmt"
import "base:intrinsics"

many :: proc(a, b, c, d, e, f, g, h, i, j, k: int) -> int {
	return a + b + c + d + e + f + g + h + i + j * k
}

sum_buf :: proc(n: int) -> int {
	local := [4]int{1, 2, 3, 4}
	p := ([^]int)(intrinsics.alloca(n * size_of(int), align_of(int)))
	for i in 0..<n {
		p[i] = i * i
	}
	q := ([^]u8)(intrinsics.alloca(100, 64))
	aligned := uintptr(q) % 64 == 0
	s := 0
	for i in 0..<n {
		s += p[i]
	}
	r := many(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, s)
	return s + local[3] + r + (aligned ? 1000000 : 0)
}

rec :: proc(d: int) -> int {
	if d == 0 {
		return 0
	}
	b := ([^]int)(intrinsics.alloca(16, 16))
	b[0] = d
	b[1] = rec(d - 1)
	return b[0] + b[1]
}

main :: proc() {
	fmt.println(sum_buf(10), sum_buf(1))
	total := 0
	for k in 0..<50 {
		buf := ([^]u8)(intrinsics.alloca(k + 1, 1))
		buf[k] = u8(k)
		total += int(buf[k])
	}
	fmt.println(total, rec(30))
	s := fmt.tprintf("%d-%s", 42, "x")
	fmt.println(s)
}
