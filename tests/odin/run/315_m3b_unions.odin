// M3B: unions: construction from each variant, nil, type switches (by value and by
// reference), single- and two-value type assertions, #no_nil, unions in structs,
// unions as parameters and results, sizes.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

Pt :: struct { x, y: i32 }
Val :: union { i64, f64, Pt, bool }
NN :: union #no_nil { u8, i32 }
Ptr :: union { ^int }
Box :: struct { tag: u8, v: Val }

describe :: proc(v: Val) -> f64 {
	switch x in v {
	case i64: return f64(x)
	case f64: return x * 10
	case Pt: return f64(x.x * 100 + x.y)
	case bool: return x ? 1 : 0
	case nil: return -1
	}
	return -2
}
make_val :: proc(i: int) -> Val {
	switch i {
	case 0: return i64(42)
	case 1: return 2.5
	case 2: return Pt{3, 4}
	case 3: return true
	}
	return nil
}
double_it :: proc(v: ^Val) {
	switch &x in v^ {
	case i64: x *= 2
	case f64: x *= 2
	case Pt: x.x *= 2
	case bool:
	}
}

main :: proc() {
	for i in 0..<5 { printf("%.1f ", describe(make_val(i))) }
	printf("\n")
	v: Val = i64(7)
	double_it(&v)
	printf("%.1f\n", describe(v))
	v = Pt{1, 2}
	double_it(&v)
	p := v.(Pt)
	printf("%d %d\n", p.x, p.y)
	f, ok := v.(f64)
	printf("%.1f %d\n", f, ok)
	q, ok2 := v.(Pt)
	printf("%d %d\n", q.y, ok2)
	printf("%d %d\n", v == nil, v != nil)
	v = nil
	printf("%d\n", v == nil)
	n: NN
	switch x in n {
	case u8: printf("u8 %d\n", x)
	case i32: printf("i32 %d\n", x)
	}
	n = i32(-5)
	switch x in n {
	case u8: printf("u8 %d\n", x)
	case i32: printf("i32 %d\n", x)
	}
	k := 9
	pu: Ptr = &k
	pp, okp := pu.(^int)
	printf("%d %d\n", pp^, okp)
	pu = nil
	_, okn := pu.(^int)
	printf("%d\n", okn)
	b := Box{1, 3.25}
	printf("%.2f %d\n", describe(b.v), b.tag)
	b.v = i64(-1)
	printf("%.2f\n", describe(b.v))
	printf("%d %d %d %d %d %d\n", size_of(Val), align_of(Val), size_of(NN), size_of(Ptr), size_of(Box), offset_of(Box, v))
}
