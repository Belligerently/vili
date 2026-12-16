package main

// M5 generated-code benchmark: core:strconv integer and float formatting and parsing.

import "core:fmt"
import "core:strconv"

N :: 150_000

main :: proc() {
	buf: [64]u8
	isum: i64 = 0
	fsum: f64 = 0
	chars := 0
	for i in 0 ..< N {
		v := i64(i) * 7919 - 500_000
		s := strconv.write_int(buf[:], v, 10)
		chars += len(s)
		p, ok := strconv.parse_i64(s)
		if ok { isum += p }
		f := f64(i) * 0.125 + 0.5
		fs := strconv.write_float(buf[:], f, 'f', 3, 64)
		chars += len(fs)
		q, fok := strconv.parse_f64(fs)
		if fok { fsum += q }
	}
	fmt.println(isum, fsum, chars)
}
