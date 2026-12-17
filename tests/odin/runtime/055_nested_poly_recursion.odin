package main

// M5.5: a polymorphic procedure declared in a body may call itself: with the same bindings
// (the instance is found while its body is checked) and with new ones (bounded depth).

import "core:fmt"

main :: proc() {
	h :: proc(n: int) -> int { if n == 0 { return 0 }; return n + h(n - 1) }
	g :: proc(x: $T, n: int) -> int { if n == 0 { return size_of(T) }; return g(x, n - 1) }
	w :: proc(x: $T, $N: int) -> int {
		when N == 0 {
			return size_of(T)
		} else {
			return w([2]T{x, x}, N - 1)
		}
	}
	fmt.println(h(10), g(u16(1), 3), g("s", 2), w(u8(1), 5))
}
