package main
foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

Err :: enum u8 { None, Bad, Worse }
U :: union { int, f64 }

get :: proc(x: int) -> (int, Err) {
	if x < 0 { return 0, .Bad }
	return x * 2, .None
}
ok :: proc(x: int) -> (int, bool) { return x + 1, x != 3 }
chk :: proc(x: int) -> Err { return .Worse if x == 7 else .None }

use1 :: proc(x: int) -> (r: int, err: Err) {
	defer printf("defer %d\n", i32(x))
	a := get(x) or_return
	chk(a) or_return
	r = a + 1
	return
}
use2 :: proc(x: int) -> bool {
	v := ok(x) or_return
	printf("v=%d\n", i32(v))
	return true
}
use3 :: proc(x: int) -> Err {
	_ = get(x) or_return
	return .None
}

main :: proc() {
	r, e := use1(5); printf("%d %d\n", i32(r), i32(e))
	r, e = use1(-1); printf("%d %d\n", i32(r), i32(e))
	r, e = use1(7); printf("%d %d\n", i32(r), i32(e))
	printf("%d %d\n", i32(use2(1)), i32(use2(3)))
	printf("%d %d\n", i32(use3(1)), i32(use3(-4)))
	printf("%d %d\n", i32(ok(3) or_else 100), i32(ok(4) or_else 100))
	u: U = 2.5
	printf("%d\n", i32(u.(int) or_else 9))
	n := 0
	for i in 0..<10 {
		v := ok(i) or_break
		n += v
	}
	m := 0
	for i in 0..<6 {
		v := ok(i) or_continue
		m += v
	}
	printf("%d %d\n", i32(n), i32(m))
}
