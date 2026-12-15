package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

Point :: struct { x, y: int }
Shape :: union { Point, f64 }

describe :: proc(a: any) {
	switch v in a {
	case int:    printf("int %lld\n", v)
	case f64:    printf("f64 %g\n", v)
	case string: printf("string %.*s\n", i32(len(v)), raw_data(v))
	case Point:  printf("point %lld %lld\n", v.x, v.y)
	case ^int:   printf("ptr to %lld\n", v^)
	case bool, u8: printf("bool or u8\n")
	case nil:    printf("nil\n")
	case:        printf("other\n")
	}
}

bump :: proc(a: any) {
	switch &v in a {
	case int: v += 100
	case Point: v.x = -1
	}
}

main :: proc() {
	x := 41
	describe(x)
	describe(3.5)
	describe("hello")
	describe(Point{1, 2})
	describe(&x)
	describe(true)
	describe(u8(1))
	describe(nil)
	describe(i16(3))
	a: any = x
	x = 42
	printf("alias %lld\n", (^int)(a.data)^)
	b: any = x + 0
	x = 43
	printf("copy %lld\n", (^int)(b.data)^)
	printf("ids %d %d %d\n", i32(a.id == int), i32(a.id == typeid_of(f64)), i32(a.id != nil))
	n, ok := a.(int)
	printf("ok %lld %d\n", n, i32(ok))
	f, ok2 := a.(f64)
	printf("not %g %d\n", f, i32(ok2))
	printf("single %lld\n", a.(int))
	bump(x)
	printf("bumped %lld\n", x)
	p := Point{5, 6}
	bump(p)
	printf("bumped point %lld\n", p.x)
	arr := [3]any{1, "two", 3.0}
	for e in arr { describe(e) }
	z: any
	printf("nil any %d\n", i32(z == nil))
	s: Shape = Point{7, 8}
	sa: any = s
	_, isu := sa.(Shape)
	printf("union in any %d\n", i32(isu))
}
