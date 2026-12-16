package main

// M5 (MC-7): a `#shared_nil` union holding a nil variant value is itself nil (upstream
// `lb_emit_store_union_variant`). Vili stored the variant's tag, so `os.Error` values
// built from `General_Error.None` / `Platform_Error(0)` compared unequal to nil and every
// core:os call reported failure. Constants keep their tag, as upstream: a global
// initialized with `Gen.None` and an explicit conversion `Inner(Gen.None)` are not nil.

import "base:runtime"

Gen :: enum u32 { None, Bad }
Plat :: enum i32 { None = 0, Neg = -3, Five = 5 }
Inner :: union #shared_nil { Gen }
Err :: union #shared_nil { Gen, Plat, ^int, []u8, Inner }

g_none: Err = Gen.None
g_bad: Err = Gen.Bad
Val :: union { int, string, f64 }
Rec :: struct { e: Err, v: Val, n: int }
g_int: Val = 7
g_str: Val = "seven"
g_rec := Rec{e = Gen.Bad, v = 2.5, n = 3}

say :: proc(b: bool) { runtime.print_string(b ? "T " : "F ") }
ret :: proc(code: i32) -> Err { return Plat(code) }
take :: proc(e: Err) -> bool { return e == nil }

main :: proc() {
	x: int
	e: Err = Gen.None
	say(e == nil)
	e = Gen.Bad
	say(e == nil)
	e = Plat(0)
	say(e == nil)
	e = Plat(-3)
	say(e == nil)
	p: ^int
	e = p
	say(e == nil)
	e = &x
	say(e == nil)
	s: []u8
	e = s
	say(e == nil)
	e = Inner(Gen.None)
	say(e == nil)
	e = Inner(Gen.Bad)
	say(e == nil)
	say(g_none == nil); say(g_bad == nil)
	ci := Inner(Gen.None)
	say(ci == nil)
	ri: Inner = Gen.None
	say(ri == nil)
	say(ret(0) == nil); say(ret(5) == nil)
	say(take(Gen.None)); say(take(Gen.Bad))
	#partial switch v in ret(0) {
	case Plat: runtime.print_string("plat ")
	case: runtime.print_string("nil ")
	}
	runtime.print_string("\n")
	switch v in g_int { case int: runtime.print_int(v); case string, f64: runtime.print_string("?") }
	switch v in g_str { case string: runtime.print_string(v); case int, f64: runtime.print_string("?") }
	#partial switch v in g_rec.e { case Gen: say(v == .Bad) }
	say(g_rec.v == 2.5); runtime.print_int(g_rec.n)
	runtime.print_string("\n")
}
