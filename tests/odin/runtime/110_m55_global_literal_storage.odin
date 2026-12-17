// M5.5 (real-world run 2, upstream tests/issues): a global initialized at startup with the
// address of a literal, a slice literal or an `any` keeps that storage for the whole program
// (it pointed into the startup procedure's stack); a call through a procedure value read
// from a checked index; a constant array declared from a value of its element type.
// (Globals boxed into `any` at startup are covered by crates/vili/tests/cli.rs: official
// dev-2026-12 crashes on them, so they cannot be compared here.)
package main

import "core:fmt"

Holder :: struct { target: ^int }
Outer  :: struct { inner: ^Inner }
Inner  :: struct { value: int }
Type       :: struct { variant: union { Array_Type } }
Array_Type :: struct { elem: ^Type }
Op :: struct { name: string, f: proc(a, b: int) -> int }

initial_value :: proc "contextless" () -> int { return 42 }

number := 7
address_of_global := &Holder{target = &number}
nested_literal    := &Outer{inner = &Inner{value = 3}}
value_from_call   := &Inner{value = initial_value()}
union_variant     := &Type{variant = Array_Type{}}
dynamic_array     := &[dynamic]int{}
runtime_ops := []Op{
	{"mul", proc(a, b: int) -> int { return a * b }},
	{"twice", proc(a, b: int) -> int {
		inner := proc(x: int) -> int { return x * 2 }
		return inner(a) + inner(b)
	}},
}

S :: struct { x: int }
CONST_ARR : [4]S : S{12345}

// Overwrites the stack the startup procedure used.
clobber :: proc() -> int {
	a: [256]int
	for &x, i in a { x = i * 7 }
	return a[255]
}

show :: proc(x: int, y: int) { fmt.println(x, y) }

main :: proc() {
	_ = clobber()
	fmt.println(address_of_global.target == &number, address_of_global.target^, nested_literal.inner.value, value_from_call.value)
	_, is_array := union_variant.variant.(Array_Type)
	append(dynamic_array, 1)
	fmt.println(is_array, len(dynamic_array))
	delete(dynamic_array^)
	n := 5
	show(n, runtime_ops[0].f(7, 3))
	fmt.println(runtime_ops[1].name, runtime_ops[1].f(7, 3))
	arr := CONST_ARR
	fmt.println(arr)
}
