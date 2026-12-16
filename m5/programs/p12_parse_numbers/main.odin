package main

import "core:fmt"
import "core:strconv"
import "core:math"

main :: proc() {
	ints := []string{"0", "42", "-17", "0x1F", "0b101", "9223372036854775807", "12abc"}
	for s in ints {
		v, ok := strconv.parse_i64(s)
		fmt.println(s, v, ok)
	}
	floats := []string{"3.14", "-0.5e-3", "1e308", "inf", "nan", "2.2250738585072014e-308"}
	for s in floats {
		v, ok := strconv.parse_f64(s)
		fmt.println(s, v, ok)
	}
	buf: [64]u8
	fmt.println(strconv.write_int(buf[:], -255, 16))
	fmt.println(strconv.write_float(buf[:], 1.0 / 7.0, 'f', 6, 64))
	fmt.println(strconv.itoa(buf[:], 123456))
	fmt.println(math.floor(2.7), math.ceil(2.1), math.round(-2.5), math.trunc(-2.7))
	fmt.println(math.sqrt(2.0), math.pow(2.0, 10), math.abs(-3), math.min(4, 9), math.max(1.5, 0.5))
	fmt.println(math.sin(0.5), math.cos(0.5), math.ln(10.0), math.exp(1.0))
	fmt.println(math.is_nan(math.nan_f64()), math.is_inf(math.inf_f64(1)), math.PI)
}
