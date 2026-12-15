package main

import "base:runtime"

Point :: struct { x, y: int }
Color :: enum { Red, Green }
My_Int :: distinct int

main :: proc() {
	a: typeid = int
	b := typeid_of(Point)
	runtime.print_u64(transmute(u64)a); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)b); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(My_Int)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(Color)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of([]^Point)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(map[string]int)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(proc(a: int) -> bool)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(struct{a: u8, b: f32})); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(bit_set[Color])); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(union{int, string})); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of([4]f32)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(string)); runtime.print_string("\n")
	if a == int { runtime.print_string("eq\n") }
}
