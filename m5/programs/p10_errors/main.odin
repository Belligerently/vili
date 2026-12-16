package main

import "core:fmt"
import "core:strconv"
import "core:os"

Parse_Error :: enum { None, Empty, Not_A_Number, Negative }

Error :: union #shared_nil { Parse_Error, os.Error }

parse_positive :: proc(s: string) -> (int, Parse_Error) {
	if len(s) == 0 { return 0, .Empty }
	n, ok := strconv.parse_int(s)
	if !ok { return 0, .Not_A_Number }
	if n < 0 { return 0, .Negative }
	return n, .None
}

sum_all :: proc(xs: []string) -> (total: int, err: Parse_Error) {
	for x in xs {
		total += parse_positive(x) or_return
	}
	return
}

open_missing :: proc() -> Error {
	_, err := os.open("/nonexistent/path/vili")
	if err != nil { return err }
	return nil
}

main :: proc() {
	fmt.println(sum_all({"1", "2", "39"}))
	fmt.println(sum_all({"1", "x"}))
	fmt.println(sum_all({"5", "-1"}))
	t, e := sum_all({})
	fmt.println(t, e == .None)
	err := open_missing()
	fmt.println(err != nil)
	v := parse_positive("12") or_else 0
	fmt.println(v)
}
