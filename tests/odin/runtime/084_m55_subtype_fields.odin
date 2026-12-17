package main

// M5.5: `#subtype` fields convert like `using` without promoting their names.
import "core:fmt"
import "base:runtime"
Base :: struct { id: int, name: string }
Derived :: struct { #subtype base: Base, extra: f64 }
Raw :: struct { n: int }
Chan :: struct($T: typeid) { #subtype impl: ^Raw `fmt:"-"` }
show :: proc(b: ^Base) { fmt.println(b.id, b.name) }
rawn :: proc(r: ^Raw) -> int { return r.n }
main :: proc() {
	d := Derived{{7, "seven"}, 1.5}
	show(&d)
	b: Base = d.base
	fmt.println(b, d.extra, size_of(Derived), offset_of(Derived, extra))
	r := Raw{42}
	c := Chan(int){&r}
	fmt.println(rawn(c), c.impl.n)
	extra()
}
U :: struct { using r: ^Raw, k: u8 }
V2 :: struct { pad: u8, #subtype inner: Base }
take :: proc(b: Base) -> string { return b.name }
extra :: proc() {
	r := Raw{5}
	u := U{&r, 1}
	fmt.println(rawn(u), u.n)
	v := V2{1, {3, "three"}}
	fmt.println(take(v))
}
