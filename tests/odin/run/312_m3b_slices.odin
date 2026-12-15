// M3B: slices and multi-pointers: slicing arrays and slices, shared backing storage,
// slice literals, lengths, `for in`, empty and nil slices.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

sum :: proc(s: []int) -> int {
	t := 0
	for v in s { t += v }
	return t
}
fill :: proc(s: []int, v: int) {
	for i in 0..<len(s) { s[i] = v + i }
}
first_last :: proc(s: []i32) -> (i32, i32) {
	return s[0], s[len(s) - 1]
}

main :: proc() {
	arr: [10]int
	for i in 0..<10 { arr[i] = i * i }
	s := arr[2:7]
	printf("%d %d %d\n", len(s), s[0], sum(s))
	fill(s[1:3], 1000)
	printf("%d %d %d %d\n", arr[2], arr[3], arr[4], arr[5])
	t := s[3:]
	u := s[:2]
	w := arr[:]
	printf("%d %d %d %d %d\n", len(t), t[0], len(u), u[1], len(w))
	lit := []i32{4, 5, 6, 7}
	a, b := first_last(lit)
	printf("%d %d %d\n", a, b, len(lit))
	e: []int
	printf("nil %d %d %d\n", len(e), e == nil, s != nil)
	e = arr[3:3]
	printf("empty %d %d\n", len(e), sum(e))
	mp: [^]int = &arr[0]
	printf("mp %d %d\n", mp[4], mp[9])
	ms := mp[2:5]
	printf("ms %d %d\n", len(ms), ms[2])
	cnt := 0
	for v, i in arr[5:] {
		if v % 2 == 0 { cnt += i }
	}
	printf("cnt %d\n", cnt)
}
