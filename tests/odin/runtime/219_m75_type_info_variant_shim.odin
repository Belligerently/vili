// M7.5: `runtime.Type_Info.variant` holds `^Type_Info_X`; the deprecated by-value forms
// `case Type_Info_X:` and `.(Type_Info_X)` still compile (upstream warns): a value case
// binds a copy of the pointee, a reference case (`&v`) the pointee itself, and the
// assertion reads through the pointer (upstream issue test type_info_variant_shim).
package main

import "base:runtime"
import "core:fmt"

Foo :: struct {
	a: int,
	b: f32,
}

kind_of :: proc(ti: ^runtime.Type_Info) -> string {
	#partial switch v in ti.variant {
	case runtime.Type_Info_Struct:
		return fmt.tprint("struct", v.field_count, v.names[1])
	case runtime.Type_Info_Integer:
		return fmt.tprint("integer", v.signed)
	case runtime.Type_Info_Float, runtime.Type_Info_Boolean:
		return "float or boolean"
	case ^runtime.Type_Info_Pointer:
		return "pointer"
	}
	return "other"
}

main :: proc() {
	ti := runtime.type_info_base(type_info_of(Foo))
	fmt.println(kind_of(ti), kind_of(type_info_of(i16)), kind_of(type_info_of(f32)), kind_of(type_info_of(^int)), kind_of(type_info_of(string)))

	#partial switch &v in ti.variant {
	case runtime.Type_Info_Struct:
		fmt.println(&v == ti.variant.(^runtime.Type_Info_Struct), rawptr(&v) == rawptr(ti.variant.(^runtime.Type_Info_Struct)))
	}

	s := ti.variant.(runtime.Type_Info_Struct)
	fmt.println(s.field_count, s.names[0])
	_, ok := ti.variant.(runtime.Type_Info_Union)
	s2, ok2 := ti.variant.(runtime.Type_Info_Struct)
	fmt.println(ok, ok2, s2.field_count)
	p := &ti.variant.(runtime.Type_Info_Struct)
	fmt.println(p.field_count)
}
