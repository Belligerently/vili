package geom

counter: int

bump :: proc() -> int { counter += 1; return counter }
get :: proc() -> ^int { return &counter }
