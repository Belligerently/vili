package main

// M5: typed C variadic parameters (`#c_vararg args: ..T`, as core:sys/posix `open` with
// `..mode_t`): each argument converts to T, then takes the C default promotions (small
// integers to int, f32 to double), as upstream `lb_emit_c_vararg`.

foreign import libc "system:System"

foreign libc {
	@(link_name = "printf") printf_u16 :: proc(fmt: cstring, #c_vararg args: ..u16) -> i32 ---
	@(link_name = "dprintf") dprintf_f32 :: proc(fd: i32, fmt: cstring, #c_vararg args: ..f32) -> i32 ---
	@(link_name = "printf_l") printf_l_i8 :: proc(locale: rawptr, fmt: cstring, #c_vararg args: ..i8) -> i32 ---
	fflush :: proc(f: rawptr) -> i32 ---
}

main :: proc() {
	m: u16 = 0o644
	printf_u16("%o %d %d\n", m, 65535, 7)
	fflush(nil)
	dprintf_f32(1, "%.3f %.1f\n", 1.25, f32(0.5))
	printf_l_i8(nil, "%d %d\n", -5, i8(127))
}
