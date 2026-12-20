// M7.5: lanes of #soa arrays of array elements (`s[i][j]`, one column each). `&s[i][j]`
// used to point into a temporary copy of the element, so writes through it were lost
// (found by running upstream tests/core/runtime); `p[j]` of an #soa pointer was refused.
package main

import "core:fmt"

main :: proc() {
	f: #soa[3][4]u16
	for j in 0 ..< 4 {
		p := &f[1][j]
		p^ = u16(70 + j)
	}
	fmt.println(f.x, f.y, f.z, f.w)
	j := 2
	f[2][j] = 5
	f[0][3] = 9
	fmt.println(f[2][j], f[0][3], f[2], f[0])
	ep := &f[1]
	fmt.println(ep[j], ep[1], ep^[1], ep^)
	ep[0] = 100
	ep[j] = 102
	pe := &ep[3]
	pe^ = 103
	ep^[1] += 1
	fmt.println(f.x, f.y, f.z, f.w)

	d: #soa[dynamic][3]f32
	defer delete(d)
	append(&d, [3]f32{1, 2, 3}, [3]f32{4, 5, 6})
	for k in 0 ..< 3 {
		q := &d[1][k]
		q^ *= 10
	}
	s := d[:]
	s[0][j] = -1
	epd := &d[0]
	epd[0] = 7
	fmt.println(d[0], d[1], d.z[0], s[1][2])

	for &v, i in f {
		v[0] = u16(i)
		w := &v[3]
		w^ = u16(i * 2)
	}
	fmt.println(f.x, f.w)

	fd := #soa[dynamic; 4][2]i32{{1, 2}, {3, 4}}
	fd[1][1] = 40
	r := &fd[0][1]
	r^ = 20
	fmt.println(fd.x, fd.y, len(fd), cap(fd))
	iterate()
	more()
}

Padded :: struct {
	a: u8,
	b: i64,
	c: u16,
}

// Lanes are read as each iteration starts; swizzles of an element read and write its
// lanes; a gathered element with padding compares equal to the same value (its padding
// was left uninitialized).
more :: proc() {
	live: #soa[2][4]u16
	live[0] = [4]u16{1, 2, 3, 4}
	seen: [4]u16
	for v, j in live[0] {
		if j == 0 {
			live.z[0] = 99
		}
		seen[j] = v
	}
	fmt.println(seen)
	f: #soa[3][4]u16
	f[1] = {1, 2, 3, 4}
	fmt.println(f[1].xy, f[1].wzyx, swizzle(f[1], 3, 0, 1), f[1].x, f[1].xx)
	f[1].yx = {7, 8}
	f[1].zw += {10, 10}
	fmt.println(f[1])
	soa: #soa[dynamic]Padded
	defer delete(soa)
	for i in 0 ..< 4 {
		append(&soa, Padded{u8(i), i64(i * 1000), u16(i * 7)})
	}
	fmt.println(soa[2] == Padded{2, 2000, 14}, pop(&soa) == Padded{3, 3000, 21}, pop_front(&soa) == Padded{0, 0, 0})
}

// `for &v in s[i]` iterated a temporary copy of the element; `T` bound by the first
// argument must accept a broadcast second one.
same :: proc(value, expected: $T) -> bool {
	return value == expected
}

iterate :: proc() {
	a := [3][2]u16{{2, 3}, {2, 3}, {2, 3}}
	fmt.println(same(a, [2]u16{2, 3}))
	b := [3]f32{1, 1, 1}
	fmt.println(same(b, 1))
	nested: #soa[2][3][2]u16
	nested[0] = [2]u16{1, 2}
	for &e in nested {
		for &v in e {
			v += 1
		}
	}
	fmt.println(nested[0], nested[1])
	dyn: #soa[dynamic][4]u16
	defer delete(dyn)
	append(&dyn, [4]u16{})
	dyn[0] = [4]u16{1, 2, 3, 4}
	for &v in dyn[0] {
		v += 5
	}
	fmt.println(dyn[0])
	iterate_ptr()
}

iterate_ptr :: proc() {
	fixed: #soa[3][4]u16
	fixed[1] = [4]u16{1, 2, 3, 4}
	ep := &fixed[1]
	got: [4]u16
	i := 0
	for v in ep^ {
		got[i] = v
		i += 1
	}
	fmt.println(got)
	for &v, j in ep^ {
		v += u16(10 * (j + 1))
	}
	fmt.println(fixed[1])
	got = {}
	i = 0
	for v in ep {
		got[i] = v
		i += 1
	}
	fmt.println(got)
	for &v in ep {
		v *= 2
	}
	#reverse for v, j in ep {
		fmt.print(v, j, "")
	}
	fmt.println(fixed[1])
	c0: #soa[2][0]u16
	n := 0
	for v in c0[0] {
		_ = v
		n += 1
	}
	fmt.println(n)
}

