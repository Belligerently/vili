package main

LIMIT :: 64

Square :: struct { side: int }
Rect :: struct { w, h: int }
Point :: struct { x, y: int }

total_calls := 0

area_square :: proc(s: Square) -> int { return s.side * s.side }
area_rect :: proc(r: Rect) -> int { return r.w * r.h }
area :: proc{area_square, area_rect}

bump :: proc(n: int) {
	defer total_calls += 1
	counter += n
}

split :: proc(p: Point) -> (int, Point) {
	return p.x, Point{0, p.y}
}
