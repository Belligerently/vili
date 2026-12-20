// M7 (ols shutdown crash): an empty string constant has a nil data pointer, as upstream; deleting one is then a no-op. cstring keeps a real pointer.
package main

import "core:fmt"

S :: struct { a: string, b: int, c: string16 }

g := ""
gs := S{a = "", b = 1, c = ""}
TABLE := [2]string{"", "x"}

get :: proc(ok: bool) -> string {
	if !ok do return ""
	return "yes"
}

main :: proc() {
	l := ""
	w: string16 = ""
	c: cstring = ""
	fmt.println(raw_data(l) == nil, raw_data(g) == nil, raw_data(gs.a) == nil, raw_data(TABLE[0]) == nil, raw_data(TABLE[1]) == nil)
	fmt.println(raw_data(w) == nil, raw_data(gs.c) == nil, rawptr(c) == nil, len(c))
	m := map[string]string{}
	m["k"] = get(false)
	for _, v in m do delete(v)
	delete(m)
	delete(get(false))
	fmt.println("ok", len(get(true)))
}
