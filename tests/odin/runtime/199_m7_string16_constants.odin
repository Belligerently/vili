// M7: string16("...") conversions are UTF-16 constants, and the length of a constant string16
// is in UTF-16 units. Vili converted them as UTF-8 strings (upstream tests/core/strings).
package main

import "core:fmt"
import "core:strings"

f :: proc(s: string16) { fmt.println(len(s), s[0], s[1]) }

S :: string16("xyz")
E :: string16("é€𝄞a")
C :: cstring16("hi")

main :: proc() {
	f(string16("abcdef"))
	f(string16("é€𝄞"))
	x := string16("abc")
	fmt.println(len(x), x[0])
	fmt.println(len(S), S[2], len(E), E[0], E[1], E[2], E[3], E[4])
	e := E
	fmt.println(len(e), e[3], e[4])
	y: string16 = "uv"
	fmt.println(len(y), y[1])
	c := C
	fmt.println(len(c))
	g := cast(string16)"zz"
	fmt.println(len(g), g[0])
	buf: [4]byte
	b := strings.builder_from_bytes(buf[:])
	n, err := strings.write_string16(&b, string16("abcdef"))
	fmt.println(n, err, strings.to_string(b))
	when len(E) == 5 { fmt.println("const len ok") }
}
