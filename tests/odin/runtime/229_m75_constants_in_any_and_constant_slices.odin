// M7.5: a constant stored in an `any` global, `@(static)` local or field of a constant
// literal was an internal error ("Any is not a scalar type"), and a global initialized from
// a named constant slice reached the static writer with a slice literal (also an internal
// error). Found by the tests/issues sweep (test_issue_statics_across_modules,
// test_issue_omitted_field_union).
package main

import "core:fmt"

Color :: enum { Red, Green, Blue }
U :: union { int, string }

g_int: any = 7
g_str: any = "seven"
g_float: any = 2.5
g_f32: any = f32(1.25)
g_enum: any = Color.Blue
g_typeid: any = typeid_of(int)
g_rune: any = 'x'
g_bool: any = true
g_complex: any = complex128(3)
g_union: U = 5

// Not tested here: a global initialized by a literal storing constants in `any` fields
// (`g := [2]Pair{{"a", 1}}`). Official dev-2026-12 prints garbage for those fields (they
// appear to refer to storage of the startup procedure); Vili prints the values. A constant
// declaration of such a literal is an error (tests/odin/reject/m75_constant_literal_with_any_field.odin).

NAMES :: []string{"x", "y", "z"}
g_names := NAMES

Info :: struct {
	name: string,
	v:    U,
}
INFOS :: []Info{{name = "one", v = 1}, {name = "two", v = "2"}}
g_infos := INFOS

counter :: proc() -> (int, any, any) {
	@(static) n: int
	@(static) v: any = 40
	@(static) s: any = "hi"
	n += 1
	return n, v, s
}

main :: proc() {
	fmt.println(g_int, g_str, g_float, g_f32, g_enum, g_typeid, g_rune, g_bool, g_complex, g_union)
	fmt.println(g_int.id == int, g_str.id == string, g_float.id == f64, g_rune.id == rune, g_enum.id == Color)
	fmt.println(g_names, len(g_names))
	g_names[0] = "w"
	fmt.println(g_names, NAMES)
	for i in g_infos {
		fmt.println(i.name, i.v)
	}
	for _ in 0 ..< 3 {
		n, v, s := counter()
		fmt.println(n, v, s, v.(int) + 2)
	}
	// The data an `any` refers to is shared by every reference to the static.
	_, v1, _ := counter()
	_, v2, _ := counter()
	fmt.println(v1.data == v2.data)
}
