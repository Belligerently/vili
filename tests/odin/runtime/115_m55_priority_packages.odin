// M5.5 release test: a program using the priority library packages (fmt, math, os, strconv,
// time, mem) builds and runs as with the official compiler, though whole-package checks of
// os, time, strconv, mem and math stop at features Vili does not support (STDLIB-SURVEY.md).
package main
import "core:fmt"
import "core:math"
import "core:os"
import "core:strconv"
import "core:time"
import "core:mem"
main :: proc() {
	fmt.println(math.sin(f64(1)), math.sqrt(f32(2)), math.floor(f64(-1.5)))
	fmt.println(strconv.parse_int("123"))
	buf: [32]u8
	fmt.println(strconv.write_float(buf[:], 3.25, 'f', 2, 64))
	fmt.println(len(os.args) > 0)
	d := time.Duration(1500) * time.Millisecond
	fmt.println(d)
	x := mem.align_forward_int(13, 8)
	fmt.println(x)
}
