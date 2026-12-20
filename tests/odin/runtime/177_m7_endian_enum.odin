// M7: enums with endian-specific base types (values native in registers, the base's byte order in memory).
package main

import "core:fmt"

Chunk :: enum u32be {
	IHDR = 'I' << 24 | 'H' << 16 | 'D' << 8 | 'R',
	PLTE = 'P' << 24 | 'L' << 16 | 'T' << 8 | 'E',
	IDAT = 'I' << 24 | 'D' << 16 | 'A' << 8 | 'T',
}

Code :: enum u16be { No_Error, Format_Error, Server_Failure, Name_Error = 30 }
Mach :: enum u16le { Unknown = 0, AMD64 = 0x8664, ARM64 = 0xAA64 }
Small :: enum i32be { Neg = -5, Zero = 0, Pos = 7 }

Header :: struct {
	len:  u32be,
	kind: Chunk,
	code: Code,
	m:    Mach,
}

U :: union { Chunk, int }

g_chunk := Chunk.PLTE
g_hdr := Header{len = 13, kind = .IDAT, code = .Name_Error, m = .ARM64}
g_taken := Code.Server_Failure

name_of :: proc(c: Chunk) -> string {
	switch c {
	case .IHDR: return "ihdr"
	case .PLTE: return "plte"
	case .IDAT: return "idat"
	}
	return "?"
}

next :: proc(c: Code) -> Code { return Code(u16(c) + 1) }

main :: proc() {
	c := Chunk.IHDR
	fmt.println(c, u32(c), transmute([4]u8)c, transmute(u32)c, size_of(Chunk), name_of(c))
	bytes := [4]u8{'P', 'L', 'T', 'E'}
	d := transmute(Chunk)bytes
	fmt.println(d, d == .PLTE, d < .IDAT, name_of(d))
	h := Header{len = 13, kind = .IHDR, code = .Format_Error, m = .AMD64}
	fmt.println(h, transmute([12]u8)h)
	fmt.println(g_chunk, g_hdr, transmute([12]u8)g_hdr)
	p := &g_taken
	p^ = next(p^)
	fmt.println(g_taken, Code(2) == g_taken, int(Code.Name_Error))
	arr := [3]Code{.No_Error, .Name_Error, .Format_Error}
	for x, i in arr { fmt.print(x, i, int(x), " ") }
	fmt.println()
	for e in Code { fmt.print(e, " ") }
	fmt.println()
	s: bit_set[Code]
	s += {.Format_Error}
	fmt.println(.Format_Error in s, min(Code), max(Code), len(Code))
	ea: #sparse[Small]string
	ea[.Neg] = "neg"
	ea[.Pos] = "pos"
	fmt.println(ea[.Neg], ea[.Pos], Small(-5), i32(Small.Neg), transmute([4]u8)Small.Neg)
	m := map[Chunk]int{}
	defer delete(m)
	m[.IDAT] = 3
	m[.IHDR] = 1
	fmt.println(m[.IDAT], m[.IHDR], len(m), .PLTE in m)
	u: U = Chunk.IDAT
	fmt.println(u, u.(Chunk))
	a: any = Mach.ARM64
	fmt.println(a, Mach.ARM64, transmute(u16)Mach.ARM64, transmute([2]u8)Mach.ARM64)
	fmt.printf("%v %d %x %s\n", c, c, Code.Name_Error, Code.Server_Failure)
	sl := arr[:]
	sl[0] = .Server_Failure
	fmt.println(arr[0], sl[1] > sl[2])
	#partial switch v := Code.Name_Error; v {
	case .No_Error..<.Server_Failure: fmt.println("low")
	case: fmt.println("other", v)
	}
	fmt.println(typeid_of(Chunk), Chunk(0x49444154))
}
