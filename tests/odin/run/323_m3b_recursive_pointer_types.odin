// Recursive types through pointers and slices (finite layouts), a linked list built on
// the stack, and mutual recursion between two struct types.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

Node :: struct {
	next: ^Node,
	v:    int,
}

Tree :: struct {
	kids:  []Tree,
	label: int,
}

A :: struct { b: ^B, x: i32 }
B :: struct { a: ^A, y: i32 }

sum :: proc(n: ^Node) -> int {
	t := 0
	for p := n; p != nil; p = p.next {
		t += p.v
	}
	return t
}

weight :: proc(t: Tree) -> int {
	w := t.label
	for k in t.kids {
		w += weight(k) * 2
	}
	return w
}

main :: proc() {
	n3 := Node{nil, 3}
	n2 := Node{&n3, 20}
	n1 := Node{&n2, 100}
	printf("%lld %lld %lld\n", i64(sum(&n1)), i64(size_of(Node)), i64(size_of(Tree)))
	leaves := [2]Tree{{nil, 1}, {nil, 2}}
	mid := [1]Tree{{leaves[:], 5}}
	root := Tree{mid[:], 7}
	printf("%lld\n", i64(weight(root)))
	a := A{nil, 1}
	b := B{&a, 2}
	a.b = &b
	printf("%d %d %d\n", a.b.a.x, a.b.y, a.b.a.b.a.b.y)
}
