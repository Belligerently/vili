package b

import s "../shared"

touch :: proc() {
	s.count += 100
}

value :: proc() -> int {
	return s.count + s.Limit
}
