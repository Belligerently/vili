// expect-error: invalid-op
// M7.5: a by-value case on Type_Info.variant names the same variant as its pointer case
// (upstream issue test type_info_variant_shim_duplicate).
// `case Type_Info_Struct:` names the same variant as `case ^Type_Info_Struct:`.
package main

import "base:runtime"

field_count :: proc(ti: ^runtime.Type_Info) -> i32 {
	#partial switch v in ti.variant {
	case ^runtime.Type_Info_Struct:
		return v.field_count
	case runtime.Type_Info_Struct:
		return v.field_count
	}
	return 0
}

main :: proc() {
	_ = field_count(type_info_of(int))
}
