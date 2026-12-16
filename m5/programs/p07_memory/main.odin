package main

import "core:fmt"
import "core:mem"

Node :: struct { value: int, next: ^Node }

main :: proc() {
	backing: [4096]u8
	arena: mem.Arena
	mem.arena_init(&arena, backing[:])
	alloc := mem.arena_allocator(&arena)
	head: ^Node
	for i in 0..<10 {
		n := new(Node, alloc)
		n.value = i * i
		n.next = head
		head = n
	}
	sum := 0
	for n := head; n != nil; n = n.next { sum += n.value }
	fmt.println("sum", sum, "used", arena.offset)
	free_all(alloc)
	fmt.println("after free_all", arena.offset)

	track: mem.Tracking_Allocator
	mem.tracking_allocator_init(&track, context.allocator)
	defer mem.tracking_allocator_destroy(&track)
	context.allocator = mem.tracking_allocator(&track)
	a := make([]int, 16)
	b := make([dynamic]f64, 0, 8)
	append(&b, 1.0)
	delete(a)
	fmt.println("live allocations", len(track.allocation_map))
	delete(b)
	fmt.println("live allocations", len(track.allocation_map), len(track.bad_free_array))

	x := [4]u32{1, 2, 3, 4}
	y: [4]u32
	mem.copy(&y, &x, size_of(x))
	fmt.println(y, mem.compare(mem.slice_to_bytes(x[:]), mem.slice_to_bytes(y[:])))
	mem.zero_slice(y[:])
	fmt.println(y, mem.align_forward_int(13, 8), mem.is_power_of_two(64))
}
