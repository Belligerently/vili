// M3B: strings: variables, length, byte indexing, slicing, comparison, switch on strings,
// string parameters and results, printing through transmute to a raw {data, len} pair.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

Raw :: struct { data: cstring, len: int }

show :: proc(s: string) {
	r := transmute(Raw)s
	printf("[%.*s] %d\n", i32(r.len), r.data, len(s))
}
pick :: proc(i: int) -> string {
	switch i {
	case 0: return "zero"
	case 1: return "one"
	}
	return "many"
}
classify :: proc(s: string) -> int {
	switch s {
	case "apple": return 1
	case "banana", "cherry": return 2
	case "": return 3
	}
	return 0
}

main :: proc() {
	s := "Hello, Odin"
	show(s)
	show(s[7:])
	show(s[:5])
	printf("%d %d %d\n", s[0], s[len(s) - 1], len("abc"))
	show(pick(0)); show(pick(1)); show(pick(7))
	printf("%d %d %d %d %d\n", classify("apple"), classify("cherry"), classify(""), classify("x"), classify(s[0:0]))
	a := "abc"
	b := "abd"
	c := "ab"
	printf("%d %d %d %d %d %d\n", a < b, a > b, c < a, a == "abc", a != b, b >= a)
	printf("%d %d\n", a == s[0:3], "Hello" == s[:5])
	n := 0
	for i in 0..<len(s) {
		if s[i] == 'o' { n += 1 }
	}
	printf("o count %d\n", n)
	e: string
	printf("empty %d %d\n", len(e), e == "")
	words := [3]string{"x", "yy", "zzz"}
	tot := 0
	for w in words { tot += len(w) }
	printf("tot %d\n", tot)
	show(words[2])
}
