package main

// M5 (found by upstream tests/issues 5043, 5097, 7037): a package-level type alias used
// inside its own value through a pointer, a map or a dynamic array. Vili refused these
// with "Cyclic reference" when the alias was resolved first.

import "core:fmt"

Node_Ptr :: ^Node
Node :: struct {
	prev, next: Node_Ptr,
	value:      int,
}

Face      :: ^FaceRec
GlyphSlot :: ^GlyphSlotRec
GlyphSlotRec :: struct { face: Face, index: int }
FaceRec :: struct { glyph: GlyphSlot, name: string }

Arena :: struct { last: ^ArenaAllocation }
_ArenaAllocation :: struct { prev: ^ArenaAllocation, size: int }
ArenaAllocation :: _ArenaAllocation

Table :: map[string]Value
List  :: [dynamic]Value
Value :: union { ^Table, ^List, i64 }

main :: proc() {
	a, b: Node
	a.value, b.value = 1, 2
	a.next, b.prev = &b, &a
	fmt.println(a.next.value, b.prev.value, size_of(Node), typeid_of(Node_Ptr))

	f: FaceRec
	g := GlyphSlotRec{face = &f, index = 7}
	f.glyph, f.name = &g, "mono"
	fmt.println(f.glyph.face.name, f.glyph.index, typeid_of(Face))

	arena: Arena
	one := ArenaAllocation{size = 16}
	two := ArenaAllocation{prev = &one, size = 32}
	arena.last = &two
	fmt.println(arena.last.size, arena.last.prev.size, typeid_of(ArenaAllocation))

	t: Table
	defer delete(t)
	l: List
	defer delete(l)
	append(&l, Value(i64(3)))
	t["n"] = 5
	t["l"] = &l
	v: Value = &t
	switch x in v {
	case ^Table: fmt.println("table", len(x^), x["n"])
	case ^List:  fmt.println("list")
	case i64:    fmt.println("int")
	}
	fmt.println(l[0], size_of(Value))
}
