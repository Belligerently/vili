// Thread-local locals with string/cstring initializers (relocations in the TLV
// template), the runtime's thread-local temp allocator through the context, and
// cstring -> string (runtime.cstring_to_string, whose cstring_len uses #simd).
package main

import "base:runtime"

foreign import libc "system:System"
foreign libc {
	pthread_create :: proc "c" (t: ^rawptr, attr: rawptr, start: proc "c" (arg: rawptr) -> rawptr, arg: rawptr) -> i32 ---
	pthread_join :: proc "c" (t: rawptr, ret: ^rawptr) -> i32 ---
}

table := [3]int{7, 8, 9}


show :: proc "contextless" () {
	@(thread_local) s: string = "hello"
	@(thread_local) p: cstring = "seven"
	runtime.print_string(s)
	runtime.print_string(" ")
	runtime.print_string(string(p))
	runtime.print_string("\n")
	s = "changed"
	p = "eight"
}

main :: proc() {
	show()
	show()
	t: rawptr
	pthread_create(&t, nil, proc "c" (arg: rawptr) -> rawptr { show(); return nil }, nil)
	pthread_join(t, nil)
	show()
	// The runtime's own thread-local temp allocator, through the real context.
	x := new(int, context.temp_allocator)
	x^ = 5
	runtime.print_int(x^)
	runtime.print_string("\n")
	free_all(context.temp_allocator)
}
