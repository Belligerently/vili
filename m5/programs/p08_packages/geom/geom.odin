package geom

import "core:math"

Vec2 :: struct { x, y: f64 }

length :: proc(v: Vec2) -> f64 { return math.sqrt(v.x * v.x + v.y * v.y) }
add :: proc(a, b: Vec2) -> Vec2 { return {a.x + b.x, a.y + b.y} }

@(private)
secret :: 7

counter: int

bump :: proc() -> int { counter += 1; return counter }
