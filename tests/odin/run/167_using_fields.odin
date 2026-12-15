package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

Header :: struct { size, align: int, tag: u8 }
Mid :: struct { using header: Header, extra: i32 }
Node :: struct { name: string `json:"name"`, using mid: Mid, value: f64 }

show :: proc(h: ^Header) { printf("header %lld %lld %d\n", h.size, h.align, i32(h.tag)) }

main :: proc() {
	n: Node
	n.size = 10
	n.align = 8
	n.tag = 3
	n.extra = 7
	n.value = 1.5
	np := &n
	np.size += 1
	printf("%lld %lld %d %d %g\n", n.size, n.mid.header.align, i32(n.tag), n.extra, n.value)
	show(&n.header)
	m := Mid{header = {1, 2, 3}, extra = 4}
	printf("%lld %d\n", m.size + m.align, m.extra)
	printf("%lld %lld\n", size_of(Node), offset_of(Node, mid))
}
