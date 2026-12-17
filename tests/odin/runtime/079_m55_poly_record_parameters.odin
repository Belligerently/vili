package main

// M5.5: parameters of a polymorphic record instance selected through its type,
// `C.D` and `Chan(f32).T` (`core:sync/chan`).
import "core:fmt"
Dir :: enum { Send = -1, Both = 0, Recv = 1 }
Chan :: struct($T: typeid, $D: Dir = Dir.Both) { x: T }
U :: union($T: typeid, $N: int) { T, [N]T }
send :: proc(c: $C/Chan($T, $D), data: T) -> bool where C.D <= .Both {
	return C.D == .Both
}
main :: proc() {
	c: Chan(int)
	r: Chan(f32, .Recv)
	fmt.println(send(c, 1), Chan(int, .Send).D, typeid_of(Chan(f32).T), size_of(U(u8, 3).T), U(u8, 3).N)
	fmt.println(typeid_of(type_of(r).T), type_of(r).D)
}
