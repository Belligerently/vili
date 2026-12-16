package flags

Bits :: enum i32 { X, Y }
Flags :: bit_set[Bits; i32]
F_OK :: Flags{}

check :: proc(amode: Flags = F_OK) -> i32 { return transmute(i32)amode }
describe :: proc(f := F_OK, n := len(F_OK_NAME)) -> int { return card(f) + n }
F_OK_NAME :: "f_ok"
