package main

import "core:fmt"
import "core:reflect"

Person :: struct {
	name: string `json:"name"`,
	age:  int    `json:"age"`,
	tags: []string,
}

Shape :: union { int, f64, string }

main :: proc() {
	p := Person{"Ada", 36, {"math", "code"}}
	fields := reflect.struct_fields_zipped(Person)
	for f in fields {
		fmt.printf("%s: %v tag=%q\n", f.name, f.type, f.tag)
	}
	fmt.println(reflect.struct_field_value_by_name(p, "age"))
	ti := type_info_of(Person)
	fmt.println(ti.size, ti.align, reflect.is_struct(ti))
	x: any = 3.5
	fmt.println(x.id, reflect.is_float(type_info_of(x.id)))
	s: Shape = "hi"
	fmt.println(reflect.union_variant_typeid(s))
	switch v in s {
	case int: fmt.println("int", v)
	case f64: fmt.println("f64", v)
	case string: fmt.println("string", v)
	}
	names := reflect.enum_field_names(reflect.Type_Kind)
	fmt.println(len(names) > 5, names[0])
	fmt.println(reflect.typeid_elem([]int), reflect.size_of_typeid(Person))
}
