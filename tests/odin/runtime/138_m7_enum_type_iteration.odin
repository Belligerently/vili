// M7 (odin-http http.odin method_parse): iterating over an enum type's values in declaration order, duplicates included, with an index; empty enums, wide and signed backing types, labelled break, continue and defer inside the loop.
package main

import "core:fmt"

Method :: enum { Get, Head, Post, Put, Delete }
Sparse :: enum i8 { A = -3, B = 7, C = 7, D = 100 }
Big :: enum u64 { X = 1 << 40, Y = 0xffff_ffff_ffff_fff0 }
Empty :: enum { }

names := [Method]string{ .Get = "GET", .Head = "HEAD", .Post = "POST", .Put = "PUT", .Delete = "DELETE" }

parse :: proc(m: string) -> (Method, bool) {
	for r in Method {
		if names[r] == m { return r, true }
	}
	return nil, false
}

main :: proc() {
	fmt.println(parse("PUT"))
	fmt.println(parse("NOPE"))
	for v, i in Sparse { fmt.println(i, v, i8(v)) }
	for v in Big { fmt.println(v, u64(v)) }
	for _ in Empty { fmt.println("never") }
	count := 0
	outer: for a in Method {
		for b in Method {
			if b == .Post { continue }
			if a == .Put { break outer }
			count += int(a) * 10 + int(b)
			defer count += 1
		}
	}
	fmt.println(count)
	for _, i in Method { fmt.print(i, "") }
	fmt.println()
}
