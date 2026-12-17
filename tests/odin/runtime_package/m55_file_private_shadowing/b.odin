package main

@(private="file")
before :: proc(x: string) -> string { return x }

@(private="file")
Packed :: struct #packed { a: u8, b: u32 }

from_b :: proc() -> (string, int) { return before("b"), size_of(Packed) }
