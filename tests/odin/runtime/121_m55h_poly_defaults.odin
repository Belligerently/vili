// M5.5 hardening (R-72): default parameter values that name the procedure's polymorphic
// parameters are checked and evaluated for each instance (upstream test 4578).
package main
import "core:fmt"

LOCAL :: 7

typed :: proc($T: typeid, x: T = T(3), y: T = cast(T)4) -> T { return x + y }
untyped :: proc($T: typeid, x := T(3)) -> T { return x }
consts :: proc(v: $T, y: T = 0, z: T = LOCAL, s := "s", p: ^T = nil) -> (T, string, bool) { return v + y + z, s, p == nil }
lit :: proc($T: typeid, p := proc(x: T) -> T { return x + x }) -> T { return p(T(5)) }
str :: proc(v: $T, p := proc(x: T) -> string { return fmt.tprint(x) }) -> string { return p(v) }
cparam :: proc($N: int, p: proc() -> int = proc() -> int { return 1 }) -> int { return N + p() }

main :: proc() {
	fmt.println(typed(int), typed(f32, 0.5), typed(f64))
	fmt.println(untyped(int), untyped(f64), untyped(u8))
	fmt.println(consts(1.5))
	fmt.println(consts(2))
	fmt.println(lit(int), lit(f32), lit(int, proc(x: int) -> int { return x }))
	fmt.println(str(3), str("s"), str(1.5))
	fmt.println(cparam(1), cparam(2))
	local :: proc(v: $T, w: T = 10) -> T { return v * w }
	fmt.println(local(2), local(0.5))
}
