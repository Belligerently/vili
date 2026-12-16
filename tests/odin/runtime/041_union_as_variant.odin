package main

// M5 (MC-8): a union that is itself a variant of another union (core:os `Error` inside
// a program's own error union) is stored with the outer union's tag for that variant.
// Vili copied it as if the two unions had the same layout, so the outer tag was garbage.

import "core:fmt"

Gen :: enum u32 { None, Exist, Not_Exist }
Plat :: enum i32 { None = 0, Busy = 16 }
Inner :: union #shared_nil { Gen, Plat }
PE :: enum { None, Empty, Bad }
Outer :: union #shared_nil { PE, Inner }
Plain :: union { int, Inner, string }

wrap :: proc(i: Inner) -> Outer { return i }
take :: proc(o: Outer) -> string {
	switch v in o {
	case PE: return "pe"
	case Inner:
		switch w in v {
		case Gen: return "gen"
		case Plat: return "plat"
		}
		return "inner-nil"
	}
	return "nil"
}

main :: proc() {
	i: Inner = Gen.Exist
	o: Outer = i
	fmt.println(o != nil, o, take(o))
	i = Plat.Busy
	fmt.println(take(wrap(i)), wrap(i))
	i = nil
	o = i
	fmt.println(o == nil, take(o))
	o = PE.Bad
	fmt.println(take(o), o)
	p: Plain = Inner(Gen.Not_Exist)
	switch v in p {
	case Inner: fmt.println("plain inner", v)
	case int, string: fmt.println("other")
	}
	p = 5
	fmt.println(p)
}
