package main

import "base:runtime"

Color :: enum u8 { Red = 1, Green = 2, Blue = 4 }
Point :: struct { x, y: f32, name: string `json:"n"` }
Shape :: union { Point, int, string }
Flags :: bit_set[Color; u16]
Handler :: proc(a: int, b: string) -> (ok: bool)
Pair :: struct #packed { a: u8, b: i32 }

show :: proc(ti: ^runtime.Type_Info) {
	runtime.print_typeid(ti.id)
	runtime.print_string(" size=")
	runtime.print_int(ti.size)
	runtime.print_string(" align=")
	runtime.print_int(ti.align)
	runtime.print_string(" flags=")
	runtime.print_u64(u64(transmute(u32)ti.type_flags))
	runtime.print_string(" kind=")
	#partial switch v in ti.variant {
	case ^runtime.Type_Info_Named:
		runtime.print_string("named ")
		runtime.print_string(v.name)
		runtime.print_string(" pkg=")
		runtime.print_string(v.pkg)
		runtime.print_string(" line=")
		runtime.print_int(int(v.loc.line))
		runtime.print_string(" base=")
		runtime.print_typeid(v.base.id)
	case ^runtime.Type_Info_Integer:
		runtime.print_string("integer signed=")
		runtime.print_int(int(v.signed))
	case ^runtime.Type_Info_Float:
		runtime.print_string("float")
	case ^runtime.Type_Info_String:
		runtime.print_string("string c=")
		runtime.print_int(int(v.is_cstring))
	case ^runtime.Type_Info_Struct:
		runtime.print_string("struct n=")
		runtime.print_int(int(v.field_count))
		runtime.print_string(" flags=")
		runtime.print_u64(u64(transmute(u8)v.flags))
		runtime.print_string(" eq=")
		runtime.print_int(int(v.equal != nil))
		for i in 0..<int(v.field_count) {
			runtime.print_string(" ")
			runtime.print_string(v.names[i])
			runtime.print_string(":")
			runtime.print_typeid(v.types[i].id)
			runtime.print_string("@")
			runtime.print_uintptr(v.offsets[i])
			runtime.print_string(v.tags[i])
		}
	case ^runtime.Type_Info_Union:
		runtime.print_string("union variants=")
		runtime.print_int(len(v.variants))
		runtime.print_string(" tag_offset=")
		runtime.print_uintptr(v.tag_offset)
		runtime.print_string(" tag=")
		runtime.print_typeid(v.tag_type.id)
		runtime.print_string(" eq=")
		runtime.print_int(int(v.equal != nil))
	case ^runtime.Type_Info_Enum:
		runtime.print_string("enum")
		for n, i in v.names {
			runtime.print_string(" ")
			runtime.print_string(n)
			runtime.print_string("=")
			runtime.print_i64(i64(v.values[i]))
		}
	case ^runtime.Type_Info_Bit_Set:
		runtime.print_string("bit_set lower=")
		runtime.print_i64(v.lower)
		runtime.print_string(" upper=")
		runtime.print_i64(v.upper)
		runtime.print_string(" explicit=")
		runtime.print_int(int(v.explicit_underlying))
		runtime.print_string(" underlying=")
		runtime.print_typeid(v.underlying.id)
	case ^runtime.Type_Info_Procedure:
		runtime.print_string("proc variadic=")
		runtime.print_int(int(v.variadic))
		runtime.print_string(" cc=")
		runtime.print_int(int(v.convention))
		params := v.params.variant.(^runtime.Type_Info_Parameters)
		for t, i in params.types {
			runtime.print_string(" ")
			runtime.print_string(params.names[i])
			runtime.print_string(":")
			runtime.print_typeid(t.id)
		}
		res := v.results.variant.(^runtime.Type_Info_Parameters)
		runtime.print_string(" ->")
		runtime.print_string(res.names[0])
	case ^runtime.Type_Info_Array:
		runtime.print_string("array count=")
		runtime.print_int(v.count)
		runtime.print_string(" elem_size=")
		runtime.print_int(v.elem_size)
	case ^runtime.Type_Info_Slice:
		runtime.print_string("slice elem_size=")
		runtime.print_int(v.elem_size)
	case ^runtime.Type_Info_Pointer:
		runtime.print_string("pointer")
		if v.elem != nil {
			runtime.print_string(" to ")
			runtime.print_typeid(v.elem.id)
		}
	case ^runtime.Type_Info_Map:
		runtime.print_string("map")
		runtime.print_int(int(v.map_info != nil))
	case:
		runtime.print_string("other")
	}
	runtime.print_string("\n")
}

main :: proc() {
	show(type_info_of(int))
	show(type_info_of(u8))
	show(type_info_of(f32))
	show(type_info_of(string))
	show(type_info_of(cstring))
	show(type_info_of(rawptr))
	show(type_info_of(^int))
	show(type_info_of(Color))
	show(type_info_of(Point))
	show(runtime.type_info_base(type_info_of(Point)))
	show(runtime.type_info_base(type_info_of(Shape)))
	show(runtime.type_info_base(type_info_of(Flags)))
	show(runtime.type_info_base(type_info_of(Handler)))
	show(runtime.type_info_base(type_info_of(Pair)))
	show(runtime.type_info_base(type_info_of(Color)))
	show(type_info_of([4]i16))
	show(type_info_of([]Point))
	show(type_info_of(map[string]int))
	id: typeid = Point
	show(type_info_of(id))
	a: any = Point{1, 2, "p"}
	show(type_info_of(a.id))
	runtime.print_int(int(type_info_of(int) == type_info_of(typeid_of(int))))
	runtime.print_string("\n")
}
