package main

// M5.5: a typed default of a polymorphic record parameter is used as given (stdlib
// survey).
import "core:fmt"
Direction :: enum { Send = -1, Both = 0, Recv = +1 }
Chan :: struct($T: typeid, $D: Direction = Direction.Both) { x: T }
main :: proc() {
	a: Chan(int)
	b: Chan(int, .Send)
	fmt.println(a, b, typeid_of(type_of(a)) == typeid_of(Chan(int, .Both)))
}
