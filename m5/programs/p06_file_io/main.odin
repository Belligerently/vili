package main

import "core:fmt"
import "core:os"
import "core:strings"

main :: proc() {
	path := "vili_m5_file_io_test.txt"
	data := "line one\nline two\nline three\n"
	err := os.write_entire_file(path, transmute([]u8)data)
	fmt.println("write ok:", err == nil)
	back, rerr := os.read_entire_file(path, context.allocator)
	defer delete(back)
	fmt.println("read ok:", rerr == nil, len(back))
	text := string(back)
	lines := strings.split_lines(strings.trim_right(text, "\n"))
	defer delete(lines)
	for l, i in lines { fmt.println(i, l) }
	f, oerr := os.open(path, {.Read, .Write, .Append})
	fmt.println("open ok:", oerr == nil)
	os.write_string(f, "line four\n")
	os.close(f)
	info, serr := os.stat(path, context.allocator)
	fmt.println("size:", info.size, serr == nil)
	os.file_info_delete(info, context.allocator)
	fmt.println("exists:", os.exists(path))
	os.remove(path)
	fmt.println("exists after remove:", os.exists(path))
	_, missing := os.read_entire_file("/nonexistent/vili", context.allocator)
	fmt.println("missing file error:", missing != nil)
}
