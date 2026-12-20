// M7 (ols core:encoding/cbor '&err^.(T)'): '&u.(T)' and '&u.?' with two values: the variant's address (nil when it does not hold it) and whether it does, also with 'or_break'.
package main

import "core:fmt"

E :: struct { field: string, n: int }
U :: union { int, E, string }

main :: proc() {
	u: U = E{"f", 3}
	p := &u
	if e, ok := &p^.(E); ok {
		e.n = 99
		fmt.println(ok, e.field)
	}
	if s, ok := &u.(string); !ok {
		fmt.println(ok, s == nil)
	}
	fmt.println(u)
	m: Maybe(int) = 5
	q, ok2 := &m.?
	q^ += 1
	fmt.println(ok2, m)
	a: any = u
	x, ok3 := &a.(U)
	fmt.println(ok3, x != nil)
	for {
		e := (&u.(E)) or_break
		e.n += 1
		break
	}
	fmt.println(u)
}
