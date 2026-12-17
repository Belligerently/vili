package main

// M5.5: procedure groups selected through a package name (stdlib survey).
import "core:fmt"
Order :: enum { Relaxed, Seq }
ld :: #force_inline proc "contextless" (x: ^int, $O: Order) -> int {
	when O == .Relaxed { return x^ } else { return x^ + 100 }
}
main :: proc() {
	v := 5
	g := ld(&v, .Relaxed) >> 1 + 1
	fmt.println(ld(&v, .Relaxed), ld(&v, .Seq), g)
}
