package main

// M5.5 (audit A-01): in a type switch on `any`, `case any:` binds the `any` that the data
// points to (as every other single-type case binds its value), while a case of several types,
// `case nil` and the default bind the switched `any` itself. core:fmt relies on this to print
// slices and arrays of `any`.

import "core:fmt"

show :: proc(x: any) {
	switch a in x {
	case any:
		fmt.println("any:", a.id == typeid_of(int), a.id == typeid_of(string))
	case int, string:
		fmt.println("int or string:", a.id)
	case nil:
		fmt.println("nil:", a.id == nil)
	case:
		fmt.println("default:", a.id)
	}
}

main :: proc() {
	inner: any = 42
	outer := any{&inner, typeid_of(any)}
	switch a in outer {
	case any:
		fmt.println("case any", a.id == typeid_of(int), (^int)(a.data)^)
	case int:
		fmt.println("int")
	}
	switch &a in outer {
	case any:
		fmt.println("case &any", a.id == typeid_of(int), (^int)(a.data)^)
		a = "replaced"
	}
	fmt.println(inner)

	s: any = "str"
	show(outer)
	show(any{&s, typeid_of(any)})
	show(7)
	show("x")
	show(nil)
	show(1.5)

	fmt.println([]any{1, "y", 2.5, true})
	fmt.println([3]any{'r', u8(9), []int{1, 2}})
	xs := []any{outer, nil}
	fmt.printf("%v %T\n", xs, xs)
}
