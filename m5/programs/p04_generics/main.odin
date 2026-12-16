package main

import "core:fmt"

Stack :: struct($T: typeid) {
	items: [dynamic]T,
}

push :: proc(s: ^Stack($T), v: T) { append(&s.items, v) }
pop_top :: proc(s: ^Stack($T)) -> (T, bool) {
	if len(s.items) == 0 { return {}, false }
	return pop(&s.items), true
}

map_slice :: proc(xs: []$T, f: proc(T) -> $U, allocator := context.allocator) -> []U {
	out := make([]U, len(xs), allocator)
	for x, i in xs { out[i] = f(x) }
	return out
}

max_of :: proc(xs: ..$T) -> T where T == int || T == f64 {
	m := xs[0]
	for x in xs[1:] { if x > m { m = x } }
	return m
}

Fixed :: struct($N: int) { data: [N]u8 }

main :: proc() {
	s: Stack(string)
	defer delete(s.items)
	push(&s, "a"); push(&s, "b")
	v, ok := pop_top(&s)
	fmt.println(v, ok, len(s.items))
	sq := map_slice([]int{1, 2, 3}, proc(x: int) -> f64 { return f64(x) * 1.5 })
	defer delete(sq)
	fmt.println(sq)
	fmt.println(max_of(3, 9, 4), max_of(1.5, -2.0))
	f: Fixed(3)
	fmt.println(size_of(f), f)
	o: Maybe(int) = 5
	if x, has := o.?; has { fmt.println("maybe", x) }
	fmt.println(typeid_of(Stack(int)), typeid_of(Fixed(3)))
}
