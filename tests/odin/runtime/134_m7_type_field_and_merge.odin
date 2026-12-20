// M7 (core:container/handle_map, core:nbio): intrinsics.type_has_field / type_field_type (direct and using fields, any) and type_merge (variant order, shared_nil kind, size).
package main

import "core:fmt"
import "base:intrinsics"

Base :: struct { id: u32 }
Thing :: struct { using base: Base, name: string, handle: Handle }
Handle :: struct { idx: u32, gen: u32 }

E1 :: enum i32 { None, A }
E2 :: enum i32 { None, B }
E3 :: enum i32 { None, C }

U1 :: union #shared_nil { E1, E2 }
Merged :: intrinsics.type_merge(U1, union #shared_nil { E2, E3 })
#assert(size_of(Merged) == 8)

Box :: struct($T: typeid) where intrinsics.type_has_field(T, "handle"), intrinsics.type_field_type(T, "handle") == Handle {
	v: T,
}

main :: proc() {
	fmt.println(intrinsics.type_has_field(Thing, "name"), intrinsics.type_has_field(Thing, "id"), intrinsics.type_has_field(Thing, "nope"), intrinsics.type_has_field(any, "id"), intrinsics.type_has_field(int, "x"))
	x: intrinsics.type_field_type(Thing, "id") = 7
	fmt.println(x, typeid_of(type_of(x)))
	b: Box(Thing)
	b.v.handle.gen = 3
	fmt.println(b.v.handle)
	m: Merged = E3.C
	fmt.println(m, size_of(Merged))
	switch v in m {
	case E1: fmt.println("e1", v)
	case E2: fmt.println("e2", v)
	case E3: fmt.println("e3", v)
	}
	m = E1.A
	fmt.println(m)
	fmt.println(typeid_of(Merged))
}
