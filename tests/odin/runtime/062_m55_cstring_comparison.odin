package main

// M5.5: `cstring` comparisons compare contents through `runtime.cstring_eq` etc.;
// comparisons with `nil` compare the pointer (stdlib survey).
import "core:fmt"
import "core:strings"
main :: proc() {
	a: cstring = "abc"
	b := strings.clone_to_cstring("abc")
	c: cstring = "abd"
	n: cstring
	fmt.println(a == b, a != b, a < c, c > a, a <= b, c >= a, a == "abc", n == nil, a == nil, n == a)
	fmt.println(rawptr(a) == rawptr(b))
	delete(b)
}
