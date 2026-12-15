package main

import "base:runtime"

// Typeids of structs with `using` fields: upstream writes such a field as
// "#subtype using name" in the canonical type string (`EntityFlags_IsSubtype` includes
// `EntityFlag_Using`). Also type information reached only through runtime records.

Point :: struct {
	x, y: f32,
	name: string,
}

Holder :: struct {
	using p: Point,
	z:       int,
}

Shape :: union {
	Point,
	[3]i16,
}

show :: proc(id: typeid) {
	runtime.print_u64(transmute(u64)id)
	runtime.print_string(" ")
	runtime.print_typeid(id)
	runtime.print_string("\n")
}

main :: proc() {
	show(typeid_of(Holder))
	show(runtime.type_info_base(type_info_of(Holder)).id)
	show(typeid_of(struct {
			using h: Holder,
			w:       u8,
		}))
	show(runtime.type_info_base(type_info_of(runtime.Type_Info_Named)).id)
	show(runtime.type_info_base(type_info_of(runtime.Type_Info_Rune)).id)
	ti := type_info_of(Point)
	runtime.print_int(ti.size)
	runtime.print_string("\n")
	s: Shape = Point{1, 2, "p"}
	p := s.(Point)
	runtime.print_string(p.name)
	runtime.print_string("\n")
	a: any = p.x
	runtime.print_typeid(a.id)
	runtime.print_string("\n")
}
