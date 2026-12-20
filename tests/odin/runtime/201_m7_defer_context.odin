// M7: a deferred statement runs with the context of its `defer` (upstream
// lb_build_defer_stmt), and emitting an early return's deferred statements left the rest of
// the procedure with the caller's context. Found by upstream tests/core/net: net.resolve
// freed temp-allocator memory with the heap allocator.
package main

import "core:fmt"
import "base:runtime"

Tag :: struct { name: string }

tag_proc :: proc(data: rawptr, mode: runtime.Allocator_Mode, size, alignment: int, old_memory: rawptr, old_size: int, loc := #caller_location) -> ([]byte, runtime.Allocator_Error) {
	t := (^Tag)(data)
	fmt.println("  ", t.name, mode)
	return runtime.heap_allocator_proc(nil, mode, size, alignment, old_memory, old_size, loc)
}

cur :: proc() -> string { return (^Tag)(context.allocator.data).name }

make_ints :: proc(allocator := context.allocator) -> []int {
	return make([]int, 4, allocator)
}

after_early_return :: proc(allocator: runtime.Allocator, early: bool) -> int {
	context.allocator = allocator
	x := make_ints()
	defer delete(x)
	if early { return 0 }
	y := make_ints()
	defer delete(y)
	return len(x) + len(y)
}

in_when :: proc(allocator: runtime.Allocator) -> (n: int, ok: bool) {
	context.allocator = allocator
	when ODIN_OS != .Windows {
		x := make_ints()
		defer delete(x)
		if len(x) == 0 { return }
	}
	return len(x), true
}

defer_before_write :: proc(allocator: runtime.Allocator, early: bool) -> int {
	defer fmt.println("   deferred sees", cur())
	context.allocator = allocator
	if early { return 0 }
	return 1
}

loops :: proc(allocator: runtime.Allocator) {
	for i in 0..<3 {
		context.allocator = allocator
		defer fmt.println("   loop deferred sees", cur(), i)
		if i == 0 { continue }
		if i == 2 { break }
		fmt.println("   body sees", cur(), i)
	}
	fmt.println("   after loop sees", cur())
}

write_in_defer :: proc(allocator: runtime.Allocator, early: bool) -> int {
	defer {
		context.allocator = allocator
		fmt.println("   deferred block sees", cur())
	}
	if early { return 0 }
	fmt.println("   body sees", cur())
	return 1
}

main :: proc() {
	other := Tag{"other"}
	a := runtime.Allocator{tag_proc, &other}
	def := Tag{"default"}
	context.allocator = runtime.Allocator{tag_proc, &def}
	for early in ([2]bool{false, true}) {
		fmt.println("after_early_return", early); fmt.println(after_early_return(a, early))
		fmt.println("defer_before_write", early); fmt.println(defer_before_write(a, early))
		fmt.println("write_in_defer", early); fmt.println(write_in_defer(a, early))
	}
	fmt.println("in_when"); fmt.println(in_when(a))
	fmt.println("loops"); loops(a)
	fmt.println("main sees", cur())
}
