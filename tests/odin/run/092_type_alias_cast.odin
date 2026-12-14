// Tests type aliases (My_Int :: i32 etc.), byte/u8 aliasing, cast(T)x and T(x) on aliased types.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

My_Int :: i32
My_U8 :: u8
Real :: f64
Flag :: bool
Big :: My_Int // alias of an alias
Counter :: u64
Small :: i16

double_it :: proc(x: My_Int) -> My_Int { return x * 2 }
takes_i32 :: proc(x: i32) -> i32 { return x + 1 }
takes_u8 :: proc(x: u8) -> u8 { return x ~ 0xFF }
half :: proc(x: Real) -> f64 { return x / 2 }

main :: proc() {
	a: My_Int = 21
	b: i32 = a          // aliases are the same type
	c := double_it(b)
	d := takes_i32(a)
	printf("a=%d b=%d c=%d d=%d\n", a, b, c, d)
	e: Big = 2147483647
	e += 1
	printf("e=%d\n", e)
	f: My_U8 = 250
	g: byte = f
	h := takes_u8(g) + My_U8(10)
	printf("f=%u g=%u h=%u\n", f, g, h)
	r: Real = 3.0
	printf("half=%f\n", half(r))
	fl: Flag = a > 20
	printf("fl=%d\n", fl)
	cnt: Counter = 0
	cnt -= 1
	printf("cnt=%llu\n", cnt)
	// conversions to and from aliased types
	x := My_Int(r * 7)
	y := Real(x) / 4
	z := cast(My_U8)x
	w := cast(Big)cast(i8)z
	printf("x=%d y=%f z=%u w=%d\n", x, y, z, w)
	v := cast(i64)-1
	u := cast(u32)v
	t := cast(f32)u
	printf("v=%lld u=%u t=%f\n", v, u, t)
	big16: u16 = 40000
	s := cast(i16)big16
	printf("s=%d\n", s)
	// another alias of a narrow type
	q: Small = -300
	printf("q*q=%d\n", q * q)
}
