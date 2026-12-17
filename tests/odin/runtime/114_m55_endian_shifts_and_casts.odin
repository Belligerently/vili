// M5.5: shifts of endian-specific integers (operand or amount) in native order, as
// upstream #7781; boolean to endian integer casts; `clamp` and a type as a `typeid` value
// for `$T` with mixed untyped operands (#7975).
package main
import "core:fmt"
main :: proc() {
	cl := clamp(3, 0.5, 2)
	same :: proc(a, b: $T) -> bool { return a == b }
	fmt.println(cl, same(typeid_of(type_of(cl)), f64), typeid_of(type_of(cl)) == f64)
	n := u64be(1) << 32
	m := u64(3)
	a := u32be(1) << m
	b := u8(1) << u64be(m)
	c := u16be(0x1234)
	c >>= u64le(4)
	d := i32be(-64) >> m
	e := u32le(0x80) >> n
	k := u64be(5)
	f := i16be(1) << k
	bb := true
	g := u64be(bb)
	h := i16be(!bb)
	fmt.println(n, a, b, c, d, e, f, g, h, transmute([8]u8)n)
}
