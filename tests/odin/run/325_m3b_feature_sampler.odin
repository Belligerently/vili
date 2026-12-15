// A sampler of M3B features not covered elsewhere: not_in and card, offset_of,
// multi-pointer indexing, pointer <-> uintptr, both type-assertion forms, a labelled break
// through defer, and [?] arrays.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

S :: struct { a: u8, b: i64, c: [3]u16 }
F :: enum { A, B, C }
U :: union #no_nil { int, f32 }

main :: proc() {
	fs := bit_set[F]{.A, .C}
	printf("%d %d\n", .B not_in fs ? 1 : 0, i32(card(fs)))
	printf("%lld %lld %lld\n", i64(offset_of(S, b)), i64(offset_of(S, c)), i64(size_of(S)))
	arr := [4]i32{10, 20, 30, 40}
	mp: [^]i32 = &arr[0]
	printf("%d %d\n", mp[2], mp[3])
	x := 7
	p := &x
	u := uintptr(p)
	q := (^int)(u)
	q^ += 1
	printf("%lld\n", i64(x))
	v: U = 3
	if n, ok := v.(int); ok { printf("int %lld\n", i64(n)) }
	f, ok2 := v.(f32)
	printf("%d %f\n", ok2 ? 1 : 0, f64(f))
	outer: for i in 0 ..< 3 {
		defer printf("defer %d\n", i32(i))
		for j in 0 ..< 3 {
			if j == 1 && i == 1 { break outer }
		}
	}
	ys := [?]u8{1, 2, 3}
	printf("%lld\n", i64(len(ys)))
}
