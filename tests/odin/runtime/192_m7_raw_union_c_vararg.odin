// M7: #raw_union values of 1, 2, 4 and 8 bytes as #c_vararg arguments (core:sys/posix semctl's
// ..semun), passed as their bytes as official does.
package main

import "core:c"
import "core:fmt"

U :: struct #raw_union { val: c.int, p: rawptr }
R2 :: struct #raw_union { a: u16, b: u8 }
R4 :: struct #raw_union { f: f32, i: u32 }
R8 :: struct #raw_union { d: f64, w: [2]u32 }

foreign import libc "system:System"
foreign libc {
	snprintf :: proc "c" (buf: [^]u8, n: c.size_t, fmt: cstring, #c_vararg args: ..U) -> c.int ---
	dprintf :: proc "c" (fd: c.int, fmt: cstring, #c_vararg args: ..R2) -> c.int ---
	sprintf :: proc "c" (buf: [^]u8, fmt: cstring, #c_vararg args: ..R4) -> c.int ---
	asprintf :: proc "c" (out: ^cstring, fmt: cstring, #c_vararg args: ..R8) -> c.int ---
	free :: proc "c" (p: rawptr) ---
}

main :: proc() {
	buf: [64]u8
	n := snprintf(&buf[0], len(buf), "%x %llx %d", U{val = 0x12345678}, U{p = rawptr(uintptr(0x1122334455667788))}, U{val = -3})
	fmt.println(string(buf[:n]))
	n = sprintf(&buf[0], "%x %x", R4{i = 0x40490fdb}, R4{f = 1})
	fmt.println(string(buf[:n]))
	s: cstring
	asprintf(&s, "%llx %f", R8{w = {1, 2}}, R8{d = 2.5})
	fmt.println(s)
	free(rawptr(s))
	fmt.println(dprintf(1, "%x %x\n", R2{a = 0xabcd}, R2{b = 7}))
}
