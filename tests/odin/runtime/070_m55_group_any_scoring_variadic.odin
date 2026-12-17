package main

// M5.5: procedure group selection with variadic `..any` members.
import "core:fmt"
B :: struct { x: int }
D :: struct { using b: B }
f :: proc(b: B) -> string { return "B" }
g :: proc(a: any) -> string { return "any" }
h :: proc(x: int) -> string { return "int" }
k :: proc(args: ..any) -> string { return "..any" }
m :: proc(x: i32, y: int) -> string { return "i32,int" }
grp :: proc { f, g }
grp2 :: proc { h, g }
grp3 :: proc { k, m }
main :: proc() {
	d: D
	fmt.println(grp(d), grp(3.5), grp(B{}), grp2(1), grp2("s"), grp2(nil), grp3(1, 2), grp3("a", 2), grp3())
}
