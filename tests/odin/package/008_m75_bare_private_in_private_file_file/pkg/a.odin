#+private file
package pkg

@(private = "package")
over :: proc() -> int { return 10 }

@(private)
over2 :: proc() -> int { return 11 }

hidden :: proc() -> int { return 100 }
