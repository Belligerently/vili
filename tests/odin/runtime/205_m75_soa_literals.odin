// M7.5: #soa[N]T compound literals, positional, named, indexed and global (upstream
// tests/core/fmt, tests/core/runtime, issue 7188).
package main
import "core:fmt"
P :: struct { x: int, s: string }
V :: struct {a: i32, b: f64, c: f32}
g := #soa[3]V{{a = 1, b = 1.0, c = 1.0}, {a = 2, b = 2.0}, {3, 3.0, 3.0}}
main :: proc() {
	f := #soa[2]P{{1, "a"}, {2, "b"}}
	fmt.println(f[0], f[1].s, len(f))
	l := #soa[2][3]f32{{1, 2, 3}, {4, 5, 6}}
	fmt.println(l[1], l.y)
	fmt.println(g[1].b, g.a, g[2])
	e := #soa[2]P{}
	fmt.println(e[1])
	n := #soa[3]P{1 = {7, "q"}}
	fmt.println(n[1], n[0])
}
