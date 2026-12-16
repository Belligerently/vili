package main

// M5: `@(deferred_in)`, `@(deferred_out)`, `@(deferred_in_out)`, `@(deferred_none)`.

import "base:runtime"

@(deferred_in=leave)
enter :: proc(n: int) -> bool { runtime.print_string("enter "); runtime.print_int(n); runtime.print_string("\n"); return true }
leave :: proc(n: int) { runtime.print_string("leave "); runtime.print_int(n); runtime.print_string("\n") }

@(deferred_out=release)
acquire :: proc() -> (int, string) { runtime.print_string("acquire\n"); return 7, "res" }
release :: proc(n: int, s: string) { runtime.print_string("release "); runtime.print_int(n); runtime.print_string(" "); runtime.print_string(s); runtime.print_string("\n") }

@(deferred_in_out=both_end)
both :: proc(a: int) -> int { return a * 2 }
both_end :: proc(a: int, r: int) { runtime.print_string("both "); runtime.print_int(a); runtime.print_string(" "); runtime.print_int(r); runtime.print_string("\n") }

@(deferred_none=bye)
hi :: proc() { runtime.print_string("hi\n") }
bye :: proc() { runtime.print_string("bye\n") }

body :: proc() -> int {
	hi()
	if enter(1) {
		runtime.print_string("inside\n")
	}
	runtime.print_string("after if\n")
	for i in 0..<2 {
		enter(10 + i)
		runtime.print_string("loop\n")
	}
	acquire()
	both(21)
	return 5
}

main :: proc() {
	r := body()
	runtime.print_int(r); runtime.print_string("\n")
}
