package main

// M7.5: `[]T{}` is the nil slice. Vili pointed it at an empty array in the stack frame,
// so `delete` of it freed a stack address (found by `vili test`'s tracking allocator in
// upstream tests/core/encoding/hxa) and `raw_data` of it was not nil.

import "core:fmt"
import "core:mem"

U :: union { []int, string }
S :: struct { a: []f32, n: int }

g := []int{}
gs := S{a = []f32{}, n = 2}

empty :: proc(x := []u8{}) -> bool { return raw_data(x) == nil }

main :: proc() {
	s := []int{}
	fmt.println(raw_data(s) == nil, len(s), s == nil)
	u: U = []int{}
	fmt.println(raw_data(u.([]int)) == nil)
	st := S{a = []f32{}, n = 1}
	fmt.println(raw_data(st.a) == nil, raw_data(g) == nil, raw_data(gs.a) == nil, empty())
	m := [3][]string{{}, {"x"}, []string{}}
	fmt.println(raw_data(m[0]) == nil, len(m[1]), raw_data(m[2]) == nil)

	// Deleting an empty literal is a no-op, as for any nil slice.
	track: mem.Tracking_Allocator
	mem.tracking_allocator_init(&track, context.allocator)
	defer mem.tracking_allocator_destroy(&track)
	context.allocator = mem.tracking_allocator(&track)
	track.bad_free_callback = mem.tracking_allocator_bad_free_callback_add_to_array
	e := []int{}
	delete(e)
	u = []int{}
	delete(u.([]int))
	fmt.println("bad frees:", len(track.bad_free_array))
}
