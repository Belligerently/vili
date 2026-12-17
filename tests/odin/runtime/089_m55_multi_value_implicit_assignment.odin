package main

// M5.5: multi-value assignment converts each value implicitly (stdlib survey).
import "core:fmt"
import "base:runtime"
E1 :: enum { None, Bad }
Error :: union #shared_nil { E1, runtime.Allocator_Error }
f :: proc() -> (int, E1) { return 3, .Bad }
g :: proc() -> (int, E1) { return 4, .None }
main :: proc() {
	n: int
	err: Error
	n, err = f()
	fmt.println(n, err)
	n, err = g()
	fmt.println(n, err, err == nil)
	buf: []byte
	if buf, err = make([]byte, 4); err != nil { fmt.println("fail") }
	fmt.println(len(buf), err)
	p: rawptr
	q: ^int
	q, err = new(int)
	p, err = q, nil
	fmt.println(p != nil)
}
