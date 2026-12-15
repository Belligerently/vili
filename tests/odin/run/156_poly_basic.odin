package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

ident :: proc(x: $T) -> T { return x }
first :: proc(s: $T/[]$E) -> E { return s[0] }
count :: proc(a: [$N]$E) -> int { return N }
scale :: proc($K: int, x: int) -> int { return K * x }
sz :: proc($T: typeid) -> int { return size_of(T) }
deref :: proc(p: ^$T) -> T { return p^ }
both :: proc(a, b: $T) -> T { return a + b }

main :: proc() {
	s := []i32{7, 8, 9}
	arr := [4]f64{}
	v := 41
	printf("%d %d %d %d\n", i32(ident(5)), first(s), i32(count(arr)), i32(scale(3, 4)))
	printf("%d %d %d %d\n", i32(sz(f32)), i32(sz([3]u16)), i32(deref(&v)), i32(both(i8(2), 3)))
	printf("%f\n", ident(2.5))
}
