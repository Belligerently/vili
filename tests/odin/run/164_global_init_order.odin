package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

log_step :: proc "contextless" (s: cstring, v: int) -> int {
	printf("init %s = %d\n", s, i32(v))
	return v
}

// Initialization follows dependencies, then source order.
c := log_step("c", b * 2)
a := log_step("a", 1)
b := log_step("b", a + helper())
d := [3]int{a, b, c}
e: int
name := make_name()

helper :: proc "contextless" () -> int { return a * 10 }
make_name :: proc "contextless" () -> string { return "gl" }

@(init)
first :: proc "contextless" () { e = c + 1 }

@(fini)
last :: proc "contextless" () { printf("fini e=%d\n", i32(e)) }

main :: proc() {
	printf("%d %d %d %d %d %d %d %.*s\n", i32(a), i32(b), i32(c), i32(d[0]), i32(d[1]), i32(d[2]), i32(e), i32(len(name)), raw_data(name))
}
