package main

// M5 generated-code benchmark: core:slice sort and a map, through the official
// standard library. Prints a checksum; every compiler must print the same.

import "core:fmt"
import "core:slice"

N :: 400_000

main :: proc() {
	xs := make([]int, N)
	defer delete(xs)
	s: u64 = 12345
	for i in 0 ..< N {
		s = s * 6364136223846793005 + 1442695040888963407
		xs[i] = int(s >> 40) % 50_000
	}
	slice.sort(xs)
	counts := make(map[int]int)
	defer delete(counts)
	for x in xs { counts[x] += 1 }
	sum := 0
	for x, i in xs { sum += x * (i % 7) }
	most, best := 0, 0
	for k, v in counts { if v > best || (v == best && k < most) { most, best = k, v } }
	fmt.println(len(counts), sum, most, best, xs[0], xs[N - 1])
}
