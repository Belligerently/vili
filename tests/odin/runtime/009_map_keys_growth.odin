package main

import "base:runtime"

Color :: enum u8 { Red, Green, Blue }
Point :: struct { x, y: i32, tag: string }
Bag :: struct { id: int, counts: map[string]int }

pr :: proc(s: string) { runtime.print_string(s) }
pi :: proc(i: int) { runtime.print_int(i); runtime.print_string(" ") }
nl :: proc() { runtime.print_string("\n") }

fill :: proc(m: ^map[int]Point, n: int) {
	for i in 0..<n {
		m[i] = Point{i32(i), i32(-i), "p"}
	}
}

sum_x :: proc(m: map[int]Point) -> (s: int) {
	for _, p in m { s += int(p.x) }
	return
}

main :: proc() {
	// Growth through many rehashes, deletions (tombstones) and reinsertions.
	big := make(map[int]int)
	for i in 0..<5000 { big[i * 31 + 7] = i }
	pi(len(big)); pi(int(cap(big) >= 5000))
	for i := 0; i < 5000; i += 2 { delete_key(&big, i * 31 + 7) }
	pi(len(big))
	for i in 0..<2500 { big[-i] = i * 2 }
	s := 0
	for k, v in big { s += k ~ v }
	pi(s); pi(len(big)); pi(big[31 * 4999 + 7]); pi(big[-7]); nl()

	// Mutation through `&v`.
	for _, &v in big { v += 1 }
	s = 0
	for _, v in big { s += v }
	pi(s); nl()

	// Struct values, procedure parameters (by pointer and by value).
	pts := make(map[int]Point)
	fill(&pts, 100)
	pi(sum_x(pts)); pi(int(pts[42].y)); pi(len(pts[3].tag)); nl()
	p, ok := pts[1000]
	pi(int(p.x)); pi(int(ok)); pi(len(p.tag)); nl()

	// Enum, f64, bool, pointer and rune keys.
	cm := make(map[Color]string)
	cm[.Red] = "red"; cm[.Blue] = "blue"
	pr(cm[.Red]); pr(" "); pi(len(cm[.Green])); pi(int(Color.Blue in cm)); nl()
	fm := make(map[f64]int)
	fm[0.5] = 1; fm[-0.0] = 2; fm[0.0] += 10; fm[1e300] = 3
	pi(fm[0.5]); pi(fm[0]); pi(len(fm)); pi(fm[1e300]); nl()
	f32m := make(map[f32]int)
	f32m[1.25] = 7
	pi(f32m[1.25]); pi(int(2.5 in f32m)); nl()
	bm := make(map[bool]int)
	bm[true] = 1; bm[false] = 2; bm[true] += 5
	pi(bm[true]); pi(bm[false]); nl()
	x, y := 1, 2
	ptm := make(map[^int]int)
	ptm[&x] = 10; ptm[&y] = 20
	pi(ptm[&x] + ptm[&y]); pi(int(nil in ptm)); nl()
	rm := make(map[rune]int)
	for r in "hello world" { rm[r] += 1 }
	pi(rm['l']); pi(rm['o']); pi(len(rm)); nl()

	// String keys: counting, `or_else`, deletion, clear.
	words := make(map[string]int)
	for w in ([]string{"a", "bb", "a", "ccc", "bb", "a", ""}) { words[w] += 1 }
	pi(words["a"]); pi(words["bb"]); pi(words[""]); pi(words["zz"] or_else -1); nl()
	dk, dv := delete_key(&words, "bb")
	pr(dk); pr(" "); pi(dv); pi(len(words)); nl()
	clear(&words)
	pi(len(words)); pi(int("a" in words)); nl()
	words["again"] = 9
	pi(words["again"]); nl()

	// A map inside a struct.
	b: Bag
	b.counts = make(map[string]int)
	b.counts["x"] = 3
	b.counts["x"] *= 4
	bp := &b
	bp.counts["y"] = 1
	pi(b.counts["x"]); pi(len(bp.counts)); nl()

	// Key-only iteration and a nil map.
	ks := 0
	for k in pts { ks += k }
	pi(ks); nl()
	nm: map[int]int
	pi(len(nm)); pi(cap(nm)); pi(nm[5]); pi(int(5 in nm)); nl()
	for k, v in nm { pi(k + v) }
	reserve(&nm, 100)
	pi(int(cap(nm) >= 100)); pi(len(nm)); nl()

	delete(big); delete(pts); delete(cm); delete(fm); delete(f32m); delete(bm); delete(ptm); delete(rm)
	delete(words); delete(b.counts); delete(nm)
}
