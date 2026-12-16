package main

import "core:fmt"
import "core:slice"

Handler :: #type proc(event: string, data: rawptr)

Bus :: struct { handlers: [dynamic]Handler }

on :: proc(b: ^Bus, h: Handler) { append(&b.handlers, h) }
emit :: proc(b: ^Bus, e: string, d: rawptr) { for h in b.handlers { h(e, d) } }

count: int

main :: proc() {
	b: Bus
	defer delete(b.handlers)
	on(&b, proc(e: string, d: rawptr) { fmt.println("first", e, (^int)(d)^) })
	on(&b, proc(e: string, d: rawptr) { count += 1 })
	n := 42
	emit(&b, "click", &n)
	emit(&b, "key", &n)
	fmt.println("count", count)
	people := []string{"carol", "al", "bob"}
	slice.sort_by(people, proc(a, b: string) -> bool { return len(a) < len(b) })
	fmt.println(people)
	apply :: proc(xs: []int, f: proc(int) -> int) { for &x in xs { x = f(x) } }
	xs := []int{1, 2, 3}
	apply(xs, proc(x: int) -> int { return x * 10 })
	fmt.println(xs)
}
