package main

// M5.5: `&&`/`||` with mixed boolean types take the left operand's type when typed;
// conditions accept any boolean type (stdlib survey).
import "core:fmt"
main :: proc() {
	ok := true
	b: b32 = true
	c: b8 = false
	x := ok && b
	y := b || ok
	z := c && b
	if ok && b { fmt.println("if") }
	g()
	fmt.println(x, y, z, typeid_of(type_of(x)), typeid_of(type_of(y)), typeid_of(type_of(z)), size_of(z))
}
g :: proc() {
	b: b32 = true
	c: b64 = false
	if b { fmt.println("b") }
	if b && !c { fmt.println("b&&!c") }
	for i := 0; b && i < 2; i += 1 { fmt.println(i) }
	x := c || b
	fmt.println(x)
}
