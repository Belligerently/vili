// M7: intrinsics.c_va_list (core:c/libc va_list, darwin arm64: one pointer), c_va_arg of scalars,
// c_va_copy, c_va_end, and a va_list passed to libc vsnprintf.
package main

import "core:fmt"
import "core:c/libc"
import "base:intrinsics"

P :: struct { a: i32, b: u8, c: f64 }

main :: proc() {
	// Darwin arm64: a va_list points at 8-byte argument slots.
	slots := [8]u64{u64(42), transmute(u64)f64(2.5), 0, 0, 0, 0, 0, 0}
	hi: cstring = "hi"
	slots[2] = u64(uintptr(rawptr(hi)))
	pv := P{-7, 9, 0.25}
	slots[4] = u64(uintptr(&pv))
	list: libc.va_list
	(^rawptr)(&list)^ = &slots[0]
	buf: [64]u8
	n := libc.vsnprintf(&buf[0], len(buf), "%d %.2f %s", &list)
	fmt.println(n, string(buf[:n]))

	(^rawptr)(&list)^ = &slots[0]
	a := intrinsics.c_va_arg(&list, i32)
	cp: libc.va_list
	intrinsics.c_va_copy(&cp, &list)
	b := intrinsics.c_va_arg(&list, f64)
	s := intrinsics.c_va_arg(&list, cstring)
	_ = intrinsics.c_va_arg(&list, uintptr)
	p := (^P)(intrinsics.c_va_arg(&list, rawptr))^
	b2 := intrinsics.c_va_arg(&cp, f64)
	intrinsics.c_va_end(&cp)
	fmt.println(a, b, s, p, b2, uintptr((^rawptr)(&list)^) - uintptr(&slots[0]), size_of(libc.va_list), align_of(libc.va_list))
}
