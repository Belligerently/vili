package lib
@(private="package") counter := 2
bump :: proc() -> int { counter += 1; return counter }
