package main

// M5: a call with several results passed as several arguments (upstream
// `check_unpack_arguments`): into fixed parameters, into an Odin variadic `..any`, mixed
// with other arguments, converted to the parameter types; `#optional_ok` calls pass one
// value. core:fmt programs write `fmt.println(f())`.

import "core:fmt"
import "core:strconv"

pair :: proc(a: int) -> (int, string) { return a * 2, "two" }
triple :: proc() -> (i32, f32, bool) { return 7, 1.5, true }
Err :: enum { None, Bad }
div :: proc(a, b: int) -> (int, Err) {
	if b == 0 { return 0, .Bad }
	return a / b, .None
}
add3 :: proc(a: i32, b: f32, c: bool) -> f32 { return f32(a) + b + (c ? 100 : 0) }
show :: proc(n: int, s: string) { fmt.println("show", n, s) }
counter := 0
tick :: proc() -> (int, int) { counter += 1; return counter, counter * 10 }

main :: proc() {
	fmt.println(pair(21))
	fmt.println("before", pair(4), "after")
	fmt.println(div(10, 3))
	fmt.println(div(1, 0))
	show(pair(5))
	fmt.println(add3(triple()))
	fmt.printf("%v-%v\n", tick())
	fmt.printf("%d %s|", pair(1)); fmt.println(tick())
	x := fmt.tprint(div(9, 3))
	fmt.println(x)
	n := strconv.parse_int("42") or_else -1
	fmt.println(n, strconv.parse_int("17"))
	fmt.println(counter)
}
