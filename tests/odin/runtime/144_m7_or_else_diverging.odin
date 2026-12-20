// M7 (core:net socket_posix.odin): the right operand of 'or_else' may be a diverging call (panic, a '-> !' procedure), which gives no value (upstream is_diverging_expr).
package main

import "core:fmt"
import "core:os"

Value :: union { int, string }

die :: proc(msg: string) -> ! {
	fmt.println("die:", msg)
	os.exit(3)
}

lookup :: proc(m: map[string]int, k: string) -> (int, bool) {
	v, ok := m[k]
	return v, ok
}

main :: proc() {
	v: Value = 42
	n := v.(int) or_else panic("not an int")
	m := map[string]int{}
	defer delete(m)
	m["a"] = 7
	a := m["a"] or_else die("missing a")
	b := lookup(m, "a") or_else die("lookup a")
	fmt.println(n, a, b)
	c := lookup(m, "zzz") or_else die("lookup zzz")
	fmt.println("unreachable", c)
}
