// M5.5: `@(disabled=true)` procedures. Calls are dropped with their arguments unevaluated; a
// disabled polymorphic procedure is not instantiated (its body is never checked); a group
// never picks a disabled member; the value can still be taken and called. Vili ran them.
package main
import "core:fmt"

DEBUG :: false
counter := 0
bump :: proc() -> int { counter += 1; return counter }

@(disabled=!DEBUG)
trace :: proc(msg: string, n: int) { fmt.println("trace", msg, n) }

@(disabled=true)
trace_poly :: proc(x: $T) { fmt.println("poly", x); this_is_not_declared(x) }

shown :: proc(x: int) { fmt.println("shown int", x) }
@(disabled=true)
hidden :: proc(x: int, y: int = 2) { fmt.println("hidden", x) }
pick :: proc{shown, hidden}

main :: proc() {
	trace("a", bump())
	trace_poly(bump())
	pick(7)
	f := trace
	f("via value", 3)
	fmt.println(counter)
}
