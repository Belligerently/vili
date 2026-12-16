package main

// M5: `#reverse for` over arrays, dynamic arrays and strings; `&&=` / `||=`;
// endian-specific integer arithmetic, comparisons and constants.

import "base:runtime"

p :: proc(i: int) { runtime.print_int(i); runtime.print_string(" ") }

BE_CONST: u32be : 0x01020304
be_global: u32be = 0x0a0b0c0d

count := 0
side :: proc() -> bool { count += 1; return true }

main :: proc() {
	a := [4]int{1, 2, 3, 4}
	#reverse for v, i in a { p(v); p(i) }
	runtime.print_string("\n")
	d: [dynamic]int
	append(&d, 10, 20, 30)
	#reverse for v in d { p(v) }
	#reverse for &v in d { v += 1 }
	for v in d { p(v) }
	runtime.print_string("\n")
	s := "héllo→"
	#reverse for r, i in s { p(int(r)); p(i) }
	runtime.print_string("\n")
	ok := true
	ok &&= len(s) > 3
	ok ||= side()
	n := false
	n ||= len(s) > 100
	n &&= side()
	p(int(ok)); p(int(n)); p(count)
	runtime.print_string("\n")
	x: u16be = 0x1234
	y: u16le = 300
	x += 1
	y = y * 2 + 7
	p(int(x)); p(int(y)); p(int(x < 5000)); p(int(transmute(u16)x))
	z: i32be = -5
	z = z * 3 - 1
	p(int(z)); p(int(z < 0)); p(int(transmute(u32)z))
	p(int(BE_CONST)); p(int(transmute(u32)BE_CONST)); p(int(be_global)); p(int(transmute(u32)be_global))
	f: f32be = 1.5
	f = f * 2
	p(int(f)); p(int(f > 2.5))
	runtime.print_string("\n")
}
