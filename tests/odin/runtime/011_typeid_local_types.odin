package main

import "base:runtime"

main :: proc() {
	Local :: struct { a: int }
	runtime.print_u64(transmute(u64)typeid_of(Local)); runtime.print_string("\n")
	{
		Inner :: enum { A, B }
		runtime.print_u64(transmute(u64)typeid_of(Inner)); runtime.print_string("\n")
	}
	runtime.print_u64(transmute(u64)typeid_of(enum {X, Y})); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(bit_set[0..<8])); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(proc "c" (x: i32, #c_vararg rest: ..any) -> i32)); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(proc(xs: ..int))); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(struct {a: int `json:"a"`, b: f32})); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(runtime.Allocator)); runtime.print_string("\n")
}
