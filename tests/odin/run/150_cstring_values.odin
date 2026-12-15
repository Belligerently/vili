package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	puts :: proc "c" (s: cstring) -> i32 ---
	strlen :: proc "c" (s: cstring) -> uint ---
}

greeting: cstring = "hello"
none: cstring

pick :: proc(i: int) -> cstring {
	if i == 0 {
		return "zero"
	}
	return greeting
}

Named :: struct {
	name: cstring,
	n:    i64,
}

main :: proc() {
	a := pick(0)
	b := pick(1)
	puts(a)
	puts(b)
	printf("%lld %d %d\n", i64(strlen(b)), none == nil, a != nil)
	arr := [3]cstring{"x", "yy", "zzz"}
	for s in arr {
		printf("%s:%lld ", s, i64(strlen(s)))
	}
	printf("\n")
	n := Named{"inner", 3}
	p := &n
	puts(p.name)
	r := rawptr(a)
	c := cstring(r)
	puts(c)
	m: [^]u8 = transmute([^]u8)b
	printf("%c\n", m[1])
}
