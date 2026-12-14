// Tests short-circuit && and || skip right operands with side effects; nested and mixed with ternaries.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

calls: i32 = 0

T :: proc(tag: i32) -> bool {
	calls += 1
	printf("T%d ", tag)
	return true
}

F :: proc(tag: i32) -> bool {
	calls += 1
	printf("F%d ", tag)
	return false
}

div_ok :: proc(a, b: i32) -> bool {
	return b != 0 && a / b > 2
}

main :: proc() {
	r := F(1) && T(2)
	printf("=> %d\n", r)
	r = T(1) && T(2) && F(3) && T(4)
	printf("=> %d\n", r)
	r = T(1) || F(2)
	printf("=> %d\n", r)
	r = F(1) || F(2) || T(3) || T(4)
	printf("=> %d\n", r)
	r = F(1) && T(2) || T(3) && F(4)
	printf("=> %d\n", r)
	r = (T(1) || T(2)) && (F(3) || T(4))
	printf("=> %d\n", r)
	r = !(F(1) || F(2)) && !T(3)
	printf("=> %d\n", r)
	printf("calls=%d\n", calls)
	printf("div_ok: %d %d %d\n", div_ok(10, 0), div_ok(10, 3), div_ok(10, 5))
	// in conditions
	if F(10) && T(11) {
		printf("bad\n")
	} else if T(12) || F(13) {
		printf("ok-elseif\n")
	}
	n := 0
	for i := 0; i < 6 && (i < 3 || T(i32(i))); i += 1 {
		n += 1
	}
	printf("loop n=%lld\n", n)
	// as call arguments
	printf("args: %d %d\n", F(20) && T(21), T(22) || F(23))
	// bool variables don't evaluate anything extra
	a := true
	b := false
	printf("vars: %d %d %d %d\n", a && b, a || b, b && T(30), a || T(31))
	printf("calls=%d\n", calls)
}
