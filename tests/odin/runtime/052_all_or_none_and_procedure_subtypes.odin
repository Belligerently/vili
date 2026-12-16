package main

// M5 (found classifying karl2d):
// - `#all_or_none` structs (a literal sets every field or none; type info flag);
// - a procedure taking a pointer to a struct whose first field is `using` some type
//   assigns to a procedure type taking a pointer to that type (upstream
//   `check_proc_params_assignable`);
// - procedures in constant compound literals.

import "core:fmt"
import "base:runtime"

Backend_State :: struct {}

Core_State :: struct {
	using _: Backend_State,
	count:   int,
}

Interface :: struct #all_or_none {
	state_type: typeid,
	init:       proc(s: ^Backend_State) -> bool,
	size:       int,
}

core_init :: proc(s: ^Core_State) -> bool {
	s.count += 1
	return s.count > 0
}

BACKEND :: Interface {
	state_type = Core_State,
	init       = core_init,
	size       = 700,
}

main :: proc() {
	st: Core_State
	b := BACKEND
	fmt.println(b.state_type, b.size, b.init(&st), st.count)
	empty: Interface = {}
	fmt.println(empty.size, empty.init == nil)
	ti := type_info_of(Interface)
	named := ti.variant.(^runtime.Type_Info_Named)
	s := named.base.variant.(^runtime.Type_Info_Struct)
	fmt.println(s.flags, typeid_of(Interface))
	f: proc(s: ^Backend_State) -> bool = core_init
	fmt.println(f(&st), st.count)
}
