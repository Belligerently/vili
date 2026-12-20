// M7 (ols collector.odin): '&m[k]' gives two values where two are wanted, the element's address and whether it is not nil (upstream Addressing_OptionalOkPtr), including with 'or_break', 'or_continue' and 'or_else'.
package main

import "core:fmt"

Sym :: struct { name: string, n: int }

main :: proc() {
	m := map[string]Sym{}
	defer delete(m)
	m["a"] = {"alpha", 1}
	m["b"] = {"beta", 2}

	p, ok := &m["a"]
	fmt.println(ok, p.name)
	p.n += 10
	q, ok2 := &m["zz"]
	fmt.println(ok2, q == nil, m["a"].n)

	found: [dynamic]string
	defer delete(found)
	for k in ([]string{"b", "x", "a"}) {
		s := (&m[k]) or_continue
		append(&found, s.name)
	}
	fmt.println(found[:])

	r: ^Sym
	for {
		r = (&m["b"]) or_break
		break
	}
	fmt.println(r.n)
	blk: {
		s := (&m["missing"]) or_break blk
		fmt.println("unreachable", s.n)
	}
	fallback := Sym{"none", 0}
	t := (&m["nope"]) or_else &fallback
	fmt.println(t.name)
}
