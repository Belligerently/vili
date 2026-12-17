package main

// M5.5: `#raw_union #packed` structs (stdlib survey).
import "core:fmt"
R :: struct #raw_union #packed { a: u8, b: u64, c: [3]u16 }
O :: struct #packed { x: u8, using _: struct #raw_union #packed { reg: u32, mem: [5]u8 }, y: u16 }
main :: proc() {
	o: O
	o.mem[4] = 7
	o.y = 3
	fmt.println(size_of(R), align_of(R), size_of(O), align_of(O), offset_of(O, y), o.mem, o.y)
}
