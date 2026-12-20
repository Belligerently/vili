package demo

import "core:fmt"
import "core:strings"

Shape :: struct {
	name:  string,
	sides: int,
}

Color :: enum { Red, Green, Blue }

make_shape :: proc(name: string, sides: int) -> Shape {
	return Shape{name = name, sides = sides}
}

describe :: proc(s: Shape) -> string {
	return strings.concatenate({s.name, "!"})
}

main :: proc() {
	sq := make_shape("square", 4)
	fmt.println(describe(sq), sq.sides)
	c := Color.Green
	fmt.println(c)
	n := len(sq.name)
	fmt.println(n)
	sq.
}
