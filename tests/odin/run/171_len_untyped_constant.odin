package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

// A constant `len`/`cap` (of a constant string or of an array) is an untyped integer
// constant, as upstream (check_builtin.cpp, BuiltinProc_len): it converts implicitly to any
// numeric type (found by the -export-semantics comparison).

N :: len("abcdef")
M :: len(#config(VILI_TEST_WORD, "hello"))
A :: [5]i16{1, 2, 3, 4, 5}

main :: proc() {
	x: f64 = N
	y: u8 = M
	arr: [7]u32
	z: f32 = len(arr)
	w: u16 = cap(arr)
	k: i8 = len(A)
	s := "runtime"
	n := len(s)
	printf("%f %d %f %d %d %d\n", x, i32(y), f64(z), i32(w), i32(k), i32(n))
	when len(A) == 5 && N > M {
		printf("constant comparison\n")
	}
}
