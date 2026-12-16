//! The initial package is checked completely wherever it lies (M5). Before, every package
//! under the Odin root was a library package resolved on demand, so an initial package
//! such as upstream's `tests/issues/X` was refused with "Undefined entry point procedure
//! 'main'" (its `main` was never declared), and an error in one of its unused procedures
//! went unreported.

use std::path::{Path, PathBuf};
use vili::loader::LoadOptions;

const OK: &str =
    "package some_test\nforeign import libc \"system:System\"\nforeign libc { puts :: proc \"c\" (s: cstring) -> i32 --- }\nmain :: proc() { puts(\"hi\") }\n";
const BAD: &str = "package some_test\nmain :: proc() {}\nunused :: proc() { x: int = \"no\" }\n";

fn root() -> PathBuf {
    let r = std::env::temp_dir().join(format!("vili-init-package-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    r
}

fn run(root: &Path, rel: &str, src: &str) -> Result<(), String> {
    let dir = root.join(rel);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.odin"), src).unwrap();
    let opts = LoadOptions { odin_root: root.to_path_buf(), ..LoadOptions::new(false) };
    vili::frontend_with(&dir, &opts, &mut vili::Timer::new()).map(|_| ())
}

#[test]
fn initial_package_under_the_odin_root_is_checked_completely() {
    let r = root();
    for rel in ["tests/issues/t1", "core/t2", "examples/t3"] {
        assert!(run(&r, &format!("{rel}/ok"), OK).is_ok(), "{rel}: valid program refused");
        let e = run(&r, &format!("{rel}/bad"), BAD).expect_err("error in an unused procedure accepted");
        assert!(e.contains("Cannot assign") || e.contains("type-mismatch") || e.contains("Cannot convert"), "{rel}: {e}");
    }
    let _ = std::fs::remove_dir_all(&r);
}
