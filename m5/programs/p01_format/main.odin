package main

import "core:fmt"

Point :: struct { x, y: int }
Color :: enum { Red, Green, Blue }

main :: proc() {
	fmt.println("Hellope!", 42, 3.5, true, 'x', "str")
	fmt.printf("%d %5d %-5d| %05d %x %X %o %b\n", 7, 42, 42, 42, 255, 255, 8, 5)
	fmt.printf("%f %.2f %8.3f %e %g\n", 3.14159, 2.5, 1.0/3.0, 12345.678, 0.000123)
	fmt.printf("%s|%10s|%-10s|%q\n", "go", "right", "left", "quoted\n")
	fmt.printf("%v %v %v\n", Point{1, 2}, Color.Green, [3]int{4, 5, 6})
	fmt.printf("%#v\n", Point{3, 4})
	fmt.printf("%c %U %%\n", 'A', '⌘')
	m := make(map[string]int)
	defer delete(m)
	m["one"] = 1
	fmt.println([]string{"a", "b"}, m)
	fmt.println(i8(-5), u16(65535), i64(-9_000_000_000), u64(18446744073709551615))
	fmt.println(f32(0.1), f64(0.1), f64(1e100), -0.0)
	s := fmt.tprintf("%d-%s", 9, "nine")
	fmt.println(s, len(s))
	buf: [32]u8
	r := fmt.bprintf(buf[:], "%03d|%v", 5, Color.Blue)
	fmt.println(r)
	fmt.eprintln("to stderr")
}
