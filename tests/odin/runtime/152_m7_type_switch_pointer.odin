// M7 (ols printer document.odin): a type switch on a pointer to a union or 'any' switches on what it points to (upstream type_deref); by value the case variable is a copy, by reference it refers to the pointee.
package main

import "core:fmt"

Text :: struct { s: string }
Nest :: struct { depth: int }
Doc :: union { Text, Nest }

describe :: proc(d: ^Doc) -> string {
	switch v in d {
	case Text: return v.s
	case Nest: return fmt.tprint("nest", v.depth)
	}
	return "nil"
}

deepen :: proc(d: ^Doc) {
	#partial switch &v in d {
	case Nest: v.depth += 1
	}
}

main :: proc() {
	a: Doc = Text{"hi"}
	b: Doc = Nest{2}
	c: Doc
	fmt.println(describe(&a), describe(&b), describe(&c))
	deepen(&b)
	deepen(&b)
	fmt.println(b)
	x := 3.5
	anyv: any = x
	pa := &anyv
	switch v in pa {
	case f64: fmt.println("f64", v)
	case: fmt.println("other")
	}
	docs := []Doc{Text{"t"}, Nest{0}}
	for &d in docs {
		switch &v in &d {
		case Text: v.s = "changed"
		case Nest: v.depth = 9
		}
	}
	fmt.println(docs)
}
