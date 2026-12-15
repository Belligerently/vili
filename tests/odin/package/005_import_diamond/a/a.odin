package a

import "../shared"

touch :: proc() {
	shared.count += 1
}

value :: proc() -> int {
	return shared.count * 10
}
