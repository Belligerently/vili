//! Worst cases for the frontend's recursive passes at the parser's nesting limits
//! (M1 review item 6.3). Runs parse → check → lower → verify → print and drop on a thread
//! with exactly `vili::FRONTEND_STACK` bytes of stack, in the unoptimized test build
//! (the deepest stack frames). A stack overflow aborts the test process.
//!
//! `VILI_STACK_PROBE_MIB=<n>` overrides the stack size, to measure the real requirement.

use vili::parser::{MAX_EXPR_HEIGHT, MAX_NESTING};

const HDR: &str = "package main\nforeign import libc \"system:System\"\nforeign libc { printf :: proc \"c\" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }\ng :: proc(a: i64) -> i64 { return a + 1 }\n";

fn prog(body: &str) -> String {
    format!("{HDR}main :: proc() {{\n x := i64(1)\n{body}\n printf(\"%lld\\n\", x)\n}}\n")
}

/// Sources at (just below) each limit, plus combinations that stack the passes' recursion.
fn worst_cases() -> Vec<(&'static str, String, bool)> {
    let n = MAX_NESTING as usize - 5; // statements/blocks nest inside `main`'s body
    let h = MAX_EXPR_HEIGHT as usize - 10;
    let flat = vec!["x"; h].join(" + ");
    let nested_paren = (0..n).fold("x".to_string(), |e, _| format!("(x + {e})"));
    let mut v = vec![
        ("blocks", prog(&format!("{} x += 1 {}", "{".repeat(n), "}".repeat(n))), true),
        (
            "for loops",
            prog(&format!("{} x += 1 {}", (0..n).map(|i| format!("for i{i} := 0; i{i} < 1; i{i} += 1 {{")).collect::<String>(), "}".repeat(n))),
            true,
        ),
        (
            "else-if chain",
            prog(&format!(" if x == 0 {{ x = 0 }}{} else {{ x = 7 }}", (1..n).map(|i| format!(" else if x == {i} {{ x += 1 }}")).collect::<String>())),
            true,
        ),
        ("parens", prog(&format!(" x = {nested_paren}")), true),
        ("calls", prog(&format!(" x = {}x{}", "g(".repeat(n), ")".repeat(n))), true),
        ("unary", prog(&format!(" x = {} x", vec!["-"; n].join(" "))), true),
        ("flat chain", prog(&format!(" x = {flat}")), true),
        ("&& chain", prog(&format!(" b := {}\n if b {{ x += 1 }}", vec!["x > 0"; h].join(" && "))), true),
        // Deepest statement nesting with the tallest expression at the bottom.
        ("blocks + flat chain", prog(&format!("{} x = {flat} {}", "{".repeat(n - 2), "}".repeat(n - 2))), true),
        // One past the limits: must be a clean `unsupported` error, not a crash.
        ("blocks over limit", prog(&format!("{} x += 1 {}", "{".repeat(n + 10), "}".repeat(n + 10))), false),
        (
            "else-if over limit",
            prog(&format!(" if x == 0 {{ x = 0 }}{}", (1..n + 10).map(|i| format!(" else if x == {i} {{ x += 1 }}")).collect::<String>())),
            false,
        ),
        ("expr over limit", prog(&format!(" x = {}", vec!["x"; h + 20].join(" + "))), false),
        ("parens over limit", prog(&format!(" x = {}x{}", "(".repeat(n + 10), ")".repeat(n + 10))), false),
    ];
    // Constant folding recursion: a tall constant expression at package scope.
    v.push(("const chain", format!("{HDR}C :: {}\nmain :: proc() {{ printf(\"%lld\\n\", i64(C)) }}\n", vec!["1"; h].join(" + ")), true));
    v
}

#[test]
fn frontend_worst_cases_fit_the_stack() {
    let stack = std::env::var("VILI_STACK_PROBE_MIB").ok().and_then(|s| s.parse::<usize>().ok()).map_or(vili::FRONTEND_STACK, |m| m << 20);
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(|| {
            for (name, src, ok) in worst_cases() {
                let r = (|| {
                    let ast = vili::parser::parse_file(&src).map_err(|d| d.msg)?;
                    let mut ck = vili::check::check(&ast).map_err(|d| d.msg)?;
                    let m = vili::lower::lower(&ast, &mut ck).map_err(|d| d.msg)?;
                    oir::verify::verify_module(&m).map_err(|e| e[0].msg.clone())?;
                    let _ = oir::print::module_str(&m);
                    Ok::<(), String>(())
                })();
                match (ok, r) {
                    (true, Err(e)) => panic!("{name}: expected to compile, got {e}"),
                    (false, Ok(())) => panic!("{name}: expected an unsupported-nesting error"),
                    (false, Err(e)) => assert!(e.contains("nesting deeper"), "{name}: {e}"),
                    (true, Ok(())) => {}
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
