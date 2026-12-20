package lib
// M7.5: `@(private)` declarations are not exported (upstream is_entity_exported).
@(private) hidden :: proc() -> int { return 1 }
visible :: proc() -> int { return hidden() }
