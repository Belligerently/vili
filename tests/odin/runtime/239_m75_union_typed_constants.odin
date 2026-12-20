// M7.5 final audit: constants of union types. `UC : U : 7` was an internal error where a
// variable was initialized from it, and `UC :: U(7)` was refused as not constant; official
// accepts both. Each is kept as its expression and converted to the union where used.
package main

import "core:fmt"

U :: union {
	int,
	f32,
	string,
}
M :: union {
	int,
}

UC : U : 7
UF : U : f32(2.5)
US : U : "hello"
UV :: U(7)
UW :: U(f32(1.25))
MC :: union{int}(3)
MM :: M(4)

show :: proc(u: U) {
	switch v in u {
	case int:
		fmt.println("int", v)
	case f32:
		fmt.println("f32", v)
	case string:
		fmt.println("string", v)
	case:
		fmt.println("nil")
	}
}

main :: proc() {
	u := UC
	v: U = UC
	w := US
	fmt.println(u, v, w, UF, UV, UW, MC, MM)
	show(UC)
	show(UF)
	show(US)
	show(UV)
	show(UW)
	arr := [3]U{UC, UV, US}
	for a in arr {
		show(a)
	}
	x := MC
	y := MM
	fmt.println(x, x.(int), y.(int), u.(int) + 1)
	fmt.println(u == UC, v == UV, w == US)
}
