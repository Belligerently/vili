// M3B minimal multi-file support: a package of two files. main.odin uses types,
// procedures, constants and globals declared in shapes.odin (and vice versa).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

counter: int

main :: proc() {
	s := Square{side = 3}
	r := Rect{w = 2, h = 5}
	printf("%d %d %d\n", area(s), area(r), LIMIT)
	bump(4)
	bump(5)
	printf("%d %d\n", counter, total_calls)
	k, rest := split(Point{7, -2})
	printf("%d %d\n", k, rest.y)
}
