// M3B: pointers to locals, fields, elements and globals; address-taken scalars; global
// aggregates and strings; distinct types; nil pointers; `---` and zero values.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

Node :: struct { val: int, next: ^Node }
Meters :: distinct f64
Id :: distinct u32

g_count: int = 3
g_node: Node
g_arr: [4]i32
g_name := "global"
g_ptr: ^int

inc :: proc(p: ^int) { p^ += 1 }
set_all :: proc(a: ^[4]i32, v: i32) {
	for &x in a { x = v }
}
list_sum :: proc(n: ^Node) -> int {
	t := 0
	for p := n; p != nil; p = p.next { t += p.val }
	return t
}

main :: proc() {
	x := 5
	inc(&x)
	inc(&x)
	px := &x
	px^ *= 10
	printf("%d %d\n", x, px^)
	inc(&g_count)
	g_ptr = &g_count
	g_ptr^ += 10
	printf("%d\n", g_count)
	set_all(&g_arr, 7)
	g_arr[2] = -1
	printf("%d %d %d\n", g_arr[0], g_arr[2], g_arr[3])
	g_node.val = 1
	n2 := Node{2, &g_node}
	n3 := Node{3, &n2}
	printf("%d\n", list_sum(&n3))
	pv := &n3.next.val
	pv^ = 20
	printf("%d %d\n", n2.val, list_sum(&n3))
	e := &g_arr[1]
	e^ = 42
	printf("%d\n", g_arr[1])
	printf("%d\n", len(g_name))
	m := Meters(2.5)
	m2 := m * 2 + Meters(1)
	id := Id(7)
	id += 1
	printf("%.2f %d %d\n", f64(m2), u32(id), size_of(Meters))
	var: [3]int = ---
	var[0] = 1
	printf("%d\n", var[0])
	np: ^Node
	printf("%d %d\n", np == nil, &n2 != nil)
	pp := &px
	pp^^ = 1
	printf("%d\n", x)
}
