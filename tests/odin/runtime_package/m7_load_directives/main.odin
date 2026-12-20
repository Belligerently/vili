// M7: compile-time file access: `#load` (as []u8, string and slices of plain data, with
// `or_else`), `#exists`, `#load_directory`, `#load_hash`, `#hash` and `#location`. Paths are
// relative to this file's directory; `..` is resolved lexically.
package main

import "core:fmt"

Pair :: struct { a, b: u16 }

text_g  := #load("data/text.txt", string)
bytes_g := #load("data/text.txt")
words_g := #load("data/u16.bin", []u16)
pairs_g := #load("./data/../data/u16.bin", []Pair)
empty_g := #load("data/empty.bin")
files_g := #load_directory("data/dir")
loc_g   := #location(main)

CONST_TEXT :: #load("data/text.txt", string)
HAS_TEXT :: #exists("data/text.txt")

main :: proc() {
	fmt.println(len(text_g), text_g == CONST_TEXT)
	fmt.println(len(bytes_g), bytes_g[0], bytes_g[len(bytes_g)-1])
	// 10 bytes as u16: 5 elements; as Pair (4 bytes): 2 (the rest is dropped, as upstream).
	fmt.println(words_g, len(words_g), pairs_g, len(pairs_g))
	fmt.println(uintptr(raw_data(words_g)) % 16 == 0, uintptr(raw_data(pairs_g)) % 16 == 0)
	fmt.println(len(empty_g), empty_g == nil, raw_data(empty_g) == nil)

	s: string = #load("data/text.txt")
	fmt.println(s[:5])
	b := #load("data/missing.txt") or_else []u8{'x', 'y'}
	fmt.println(string(b))
	c := #load("data/missing.txt", string) or_else "fallback"
	fmt.println(c)
	d := #load("data/text.txt") or_else #load("data/missing.txt")
	fmt.println(len(d))

	fmt.println(HAS_TEXT, #exists("data/missing.txt"), #exists("data"), #exists("data/dir/a.txt"))
	when #exists("data/text.txt") {
		fmt.println("when #exists")
	}

	for f in files_g {
		fmt.println(f.name, len(f.data), string(f.data), f.data == nil)
	}
	local := #load_directory("data/dir")
	fmt.println(len(local))

	fmt.println(u64(#load_hash("data/fox.txt", "adler32")), u64(#load_hash("data/fox.txt", "crc32")), u64(#load_hash("data/fox.txt", "crc64")))
	fmt.println(u64(#load_hash("data/fox.txt", "fnv32")), u64(#load_hash("data/fox.txt", "fnv64")), u64(#load_hash("data/fox.txt", "fnv32a")), u64(#load_hash("data/fox.txt", "fnv64a")))
	fmt.println(u64(#load_hash("data/fox.txt", "murmur32")), u64(#load_hash("data/fox.txt", "murmur64")), u64(#load_hash("data/empty.bin", "crc32")))
	fmt.println(u64(#hash("", "murmur32")), u64(#hash("a", "murmur32")), u64(#hash("ab", "murmur32")), u64(#hash("abc", "murmur32")), u64(#hash("abcdefg", "murmur64")))

	l := #location()
	fmt.println(l.line, l.column, l.procedure)
	fmt.println(loc_g.line, loc_g.column, loc_g.procedure == "")
	x := 5
	lx := #location(x)
	fmt.println(lx.line, lx.column, lx.procedure, x)
	lp := #location(describe)
	fmt.println(lp.line, lp.column, lp.procedure == "")
	describe()
}

describe :: proc() {
	Local :: 3
	ll := #location(Local)
	fmt.println(ll.line, ll.column, ll.procedure, Local)
}
