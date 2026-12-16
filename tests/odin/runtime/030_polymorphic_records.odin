package main

// M5: polymorphic structs and unions (`Maybe(T)`), with type and constant parameters,
// self-reference, procedure patterns over instances and `where` clauses.

import "base:runtime"

Pair :: struct($K, $V: typeid) { key: K, value: V }
Buf :: struct($N: int, $T: typeid) where N > 0 { data: [N]T, len: int }
Node :: struct($T: typeid) { value: T, next: ^Node(T) }
Opt :: union($T: typeid) { T }

push :: proc(b: ^Buf($N, $T), v: T) { b.data[b.len] = v; b.len += 1 }
sum :: proc(n: ^Node($T)) -> T {
	s: T
	for p := n; p != nil; p = p.next { s += p.value }
	return s
}
is_some :: proc(o: $O/Opt) -> bool { return o != nil }
twice :: proc(x: $T) -> T where size_of(T) == 8 { return x + x }

main :: proc() {
	p := Pair(string, int){"k", 3}
	runtime.print_string(p.key); runtime.print_int(p.value); runtime.print_string("\n")
	b: Buf(4, i32)
	push(&b, 5); push(&b, 6)
	runtime.print_int(b.len); runtime.print_int(int(b.data[1])); runtime.print_string("\n")
	runtime.print_int(size_of(Buf(4, i32))); runtime.print_int(size_of(Pair(u8, f64))); runtime.print_string("\n")
	n2 := Node(int){value = 2}
	n1 := Node(int){value = 1, next = &n2}
	runtime.print_int(sum(&n1)); runtime.print_string("\n")
	o: Opt(int) = 4
	m: Maybe(string)
	runtime.print_int(int(is_some(o))); runtime.print_int(int(is_some(Opt(f32){}))); runtime.print_string("\n")
	if v, ok := o.?; ok { runtime.print_int(v) }
	runtime.print_int(int(m == nil)); runtime.print_string("\n")
	runtime.print_int(twice(21)); runtime.print_string("\n")
	if typeid_of(Pair(int, int)) == typeid_of(Pair(int, int)) && typeid_of(Pair(int, int)) != typeid_of(Pair(int, u8)) {
		runtime.print_string("identity ok\n")
	}
	runtime.print_u64(transmute(u64)typeid_of(Maybe(int))); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(Pair(string, int))); runtime.print_string("\n")
	runtime.print_u64(transmute(u64)typeid_of(Buf(4, i32))); runtime.print_string("\n")
}
