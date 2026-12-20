// M7.5: the order of evaluation in assignments, as upstream `lb_build_assign_stmt`: every
// target's address (indices, map keys, pointers returned by calls), left to right, then the
// values, then the stores; for `op=`, the address, then the value, then the load. Vili
// evaluated the values first; found when upstream's tests/core/compress built (its LZ4 test
// inputs come from `data[i + int(next(g) % u32(n))] = u8(next(g))`).
package main

import "core:fmt"

n: int
next :: proc() -> int { n += 1; return n }
trace: [dynamic]int
note :: proc(v: int) -> int { append(&trace, v); return v }

S :: struct { a: [4]int, f: f32 }
BF :: bit_field u32 { lo: u8 | 8, hi: u16 | 12 }
P :: struct { x, y: i32 }

store: [4]S
cell :: proc() -> ^S { return &store[note(next()) % 4] }
two :: proc() -> (int, int) { return note(next()), note(next()) }
maybe :: proc(ok: bool) -> (int, bool) { return note(next()), ok }
fails :: proc() -> (r: int, ok: bool) {
	a: [4]int
	a[note(next()) % 4] = maybe(false) or_return
	return a[0], true
}

main :: proc() {
	defer delete(trace)
	a: [8]int
	a[next()] = next() * 10
	m: map[int]int
	defer delete(m)
	m[next()] = next()
	m[next()] += next()
	cell().a[next() % 4] = next()
	cell().f += f32(next())
	b: [8]int
	b[next() % 8] += next()
	x, y: [8]int
	x[next() % 8], y[next() % 8] = next(), next()
	_, x[next() % 8] = next(), next()
	x[next() % 8], y[next() % 8] = two()
	// Values that create blocks.
	t := true
	a[next() % 8] = t ? next() : -1
	a[next() % 8] = (maybe(true) or_else -1)
	a[next() % 8] += (maybe(false) or_else next())
	r, ok := fails()
	// Bit_field, #soa and swizzle places.
	f: BF
	f.hi = u16(note(next())) * u16(note(next()) + 1)
	soa: #soa[4]P
	soa[note(next()) % 4].x = i32(note(next()))
	soa[note(next()) % 4].y += i32(note(next()))
	v: [4]int
	v.zx = {note(next()), note(next())}
	ptr := &a
	ptr[note(next()) % 8] = note(next()) + 100
	// Parallel assignment reads every value before any store, aggregates included (a
	// version of this change stored `s1` before reading it for `s2`).
	s1, s2 := S{{1, 2, 3, 4}, 1.5}, S{{5, 6, 7, 8}, 2.5}
	s1, s2 = s2, s1
	store[1], store[2] = store[2], store[1]
	q := [2][3]int{{1, 2, 3}, {4, 5, 6}}
	q[0], q[1] = q[1], q[0]
	q[0], q[1][note(next()) % 3] = q[1], q[0][0]
	fmt.println(s1, s2, q)
	fmt.println(a, b, x, y)
	fmt.println(len(m), m[3], m[4], m[5], m[6], store, f.lo, f.hi, soa[:], v, r, ok)
	fmt.println(trace[:])
}
