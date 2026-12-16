package main

// M5: core:math declares its transcendental functions as LLVM intrinsics in a
// `foreign _` block with `default_calling_convention="none"` (`llvm.sin.f64`, ...). Vili
// calls the equal libm functions; the results are printed as exact bit patterns.

import "core:fmt"
import "core:math"

main :: proc() {
	xs := []f64{0, 0.5, -1.25, 3.0, 1e-300, 1e10, math.PI}
	for x in xs {
		fmt.printfln("%x %x %x %x", transmute(u64)math.sin(x), transmute(u64)math.cos(x), transmute(u64)math.exp(x), transmute(u64)math.pow(x, 1.5))
		fmt.printfln("%x %x %x", transmute(u64)math.fmuladd(x, 3.1, -0.7), transmute(u64)math.sqrt(abs(x)), transmute(u64)math.floor(x))
	}
	ys := []f32{0, 0.5, -1.25, 3.0, 1e-30, 1e10}
	for y in ys {
		fmt.printfln("%x %x %x %x %x", transmute(u32)math.sin(y), transmute(u32)math.cos(y), transmute(u32)math.exp(y), transmute(u32)math.pow(y, 2.5), transmute(u32)math.fmuladd(y, 1.1, 0.3))
	}
	fmt.println(math.ln(10.0), math.log2(1024.0), math.log10(0.001), math.tan(f32(0.25)))
}
