package main

// M5 regressions (multi-package, with base:runtime and core:fmt):
// - a package global whose address is taken in its own package (`counter += 1` through a
//   procedure) is read from another package before and after the change (p08, MC: the
//   global was not marked address-taken across packages);
// - a parameter default naming a constant of the declaring package (`amode := F_OK`),
//   resolved in that package's scope (core:os -> core:sys/posix `access`);
// - `&m[k]` on a map element, a `using` pointer field, `type_is_ordered`.

import "base:intrinsics"
import "core:fmt"
import g "geom"
import "flags"

Base :: struct { id: int, name: string }
Wrapper :: struct { using base: ^Base, extra: int }

ordered :: proc($T: typeid) -> bool { return intrinsics.type_is_ordered(T) }

main :: proc() {
	fmt.println(g.counter, g.bump(), g.counter)
	p := &g.counter
	p^ += 10
	fmt.println(g.bump(), g.get()^)
	fmt.println(flags.check(), flags.check(flags.Flags{.X}), flags.describe())

	m := make(map[string]int)
	defer delete(m)
	m["a"] = 1
	if e := &m["a"]; e != nil { e^ += 41 }
	fmt.println(m["a"], len(m))

	b := Base{7, "seven"}
	w := Wrapper{&b, 3}
	w.id += 1
	fmt.println(w.id, w.name, b.id, w.extra)

	fmt.println(ordered(int), ordered(string), ordered(bool), ordered(rune), ordered(f32), ordered(^int))
}
