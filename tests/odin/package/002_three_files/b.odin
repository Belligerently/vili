package main

Color :: enum u8 { Red = 1, Green, Blue }
Value :: union { int, f64 }
Style :: enum { Bold, Italic, Under }
Flags :: bit_set[Style; u8]

report :: proc(c: Color) {
	switch c {
	case .Red: printf("red\n")
	case .Green: printf("green %d\n", int(c))
	case .Blue: printf("blue\n")
	}
}

describe :: proc(v: Value) {
	switch x in v {
	case int: printf("int %d\n", x)
	case f64: printf("f64 %.2f\n", x)
	}
}
