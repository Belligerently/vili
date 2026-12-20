#+feature dynamic-literals
// M7 (ols): dynamic array and map literals under '#+feature dynamic-literals': positional, indexed and ranged elements, nested literals, struct and enum keys, a repeated key (the last value wins), element evaluation order, a global and a "c" procedure.
package main

import "core:fmt"
import "core:slice"
import "base:runtime"

Point :: struct { x, y: int }
Kind :: enum { A, B, C }

order: [dynamic]int

note :: proc(n: int) -> int {
	append(&order, n)
	return n
}

Keywords := map[string]Kind{"alpha" = .A, "beta" = .B}
Primes := [dynamic]int{2, 3, 5, 7}

sorted_keys :: proc(m: map[$K]$V) -> []K {
	ks := make([]K, len(m))
	i := 0
	for k in m { ks[i] = k; i += 1 }
	return ks
}

from_c :: proc "c" () -> int {
	context = runtime.default_context()
	d := [dynamic]f64{1.5, 2.5}
	defer delete(d)
	return len(d)
}

main :: proc() {
	d := [dynamic]int{1, 2, 3}
	append(&d, 4)
	fmt.println(d, len(d), cap(d) >= 4)
	delete(d)

	sparse := [dynamic]string{1 = "one", 4 = "four", 2..=3 = "mid"}
	fmt.println(len(sparse), sparse)
	delete(sparse)

	pts := [dynamic]Point{{1, 2}, {x = 3}, Point{5, 6}}
	fmt.println(pts)
	delete(pts)

	nested := [dynamic][dynamic]int{{1}, {2, 3}, {}}
	fmt.println(len(nested), nested[1], len(nested[2]))
	for x in nested { delete(x) }
	delete(nested)

	m := map[string]int{"a" = 1, "b" = 2, "a" = 3}
	fmt.println(len(m), m["a"], m["b"], "c" in m)
	delete(m)

	pm := map[Point]string{{1, 2} = "p12", {3, 4} = "p34"}
	fmt.println(len(pm), pm[{1, 2}], pm[Point{3, 4}])
	delete(pm)

	em := map[Kind][dynamic]int{.A = {1, 2}, .C = {3}}
	fmt.println(len(em), em[.A], em[.C], len(em[.B]))
	for _, v in em { delete(v) }
	delete(em)

	ev := [dynamic]int{note(1), note(2), note(3)}
	mv := map[int]int{note(10) = note(11), note(20) = note(21)}
	fmt.println(order[:], ev[:], mv[10], mv[20])
	delete(ev); delete(mv); delete(order)

	ks := sorted_keys(Keywords)
	slice.sort(ks)
	fmt.println(ks, Keywords["beta"], Primes[:])
	delete(ks)

	fmt.println(from_c())
	empty := [dynamic]int{}
	fmt.println(len(empty), empty == nil)
}
