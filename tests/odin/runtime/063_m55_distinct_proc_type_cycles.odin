package main

// M5.5: distinct and procedure types that refer to themselves through pointers or
// parameters are not cycles (`core:thread`, `core:encoding/json`).
import "core:fmt"
Thread_Proc :: #type proc(^Thread)
Thread :: struct { procedure: Thread_Proc, data: int }
Value :: union { i64, Array, Object }
Array :: distinct [dynamic]Value
Object :: distinct map[string]Value
run :: proc(t: ^Thread) { fmt.println("run", t.data) }
main :: proc() {
	t := Thread{run, 3}
	t.procedure(&t)
	v: Value = i64(4)
	fmt.println(v, size_of(Value), size_of(Array))
}
