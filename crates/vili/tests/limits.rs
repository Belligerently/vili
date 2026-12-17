//! Worst cases for the frontend's recursive passes at the parser's nesting limits
//! (M1 review item 6.3). Runs parse → check → lower → verify → print and drop on a thread
//! with exactly `vili::FRONTEND_STACK` bytes of stack, in the unoptimized test build
//! (the deepest stack frames). A stack overflow aborts the test process.
//!
//! `VILI_STACK_PROBE_MIB=<n>` overrides the stack size, to measure the real requirement.
//!
//! M5.5 hardening: the parser now also applies upstream's 100-level nesting limit (a syntax
//! error, `NESTING_LIMIT`), which most shapes reach long before Vili's own stack-safety limits
//! (`MAX_NESTING`, `MAX_EXPR_HEIGHT`, `[unsupported]`). Every shape is therefore run twice:
//! just below upstream's limit, where it must compile, and just below Vili's own limits,
//! where it must compile or stop with a clean nesting error, never crash.

use vili::parser::{MAX_EXPR_HEIGHT, MAX_NESTING, NESTING_LIMIT};

const HDR: &str = "package main\nforeign import libc \"system:System\"\nforeign libc { printf :: proc \"c\" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }\ng :: proc(a: i64) -> i64 { return a + 1 }\n";

fn prog(body: &str) -> String {
    format!("{HDR}main :: proc() {{\n x := i64(1)\n{body}\n printf(\"%lld\\n\", x)\n}}\n")
}

/// Whether a shape at depth `n` (and expression height `h`) must compile.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Expect {
    Compiles,
    CompilesOrNestingError,
    NestingError,
}

/// Sources at (just below) each limit, plus combinations that stack the passes' recursion.
fn worst_cases(n: usize, h: usize, below: Expect) -> Vec<(&'static str, String, Expect)> {
    let over = Expect::NestingError;
    let flat = vec!["x"; h].join(" + ");
    let nested_paren = (0..n).fold("x".to_string(), |e, _| format!("(x + {e})"));
    let mut v = vec![
        ("blocks", prog(&format!("{} x += 1 {}", "{".repeat(n), "}".repeat(n))), below),
        (
            "for loops",
            prog(&format!("{} x += 1 {}", (0..n).map(|i| format!("for i{i} := 0; i{i} < 1; i{i} += 1 {{")).collect::<String>(), "}".repeat(n))),
            below,
        ),
        (
            "else-if chain",
            prog(&format!(" if x == 0 {{ x = 0 }}{} else {{ x = 7 }}", (1..n).map(|i| format!(" else if x == {i} {{ x += 1 }}")).collect::<String>())),
            below,
        ),
        ("parens", prog(&format!(" x = {nested_paren}")), below),
        ("calls", prog(&format!(" x = {}x{}", "g(".repeat(n), ")".repeat(n))), below),
        ("unary", prog(&format!(" x = {} x", vec!["-"; n].join(" "))), below),
        ("flat chain", prog(&format!(" x = {flat}")), below),
        ("&& chain", prog(&format!(" b := {}\n if b {{ x += 1 }}", vec!["x > 0"; h].join(" && "))), below),
        // Deepest statement nesting with the tallest expression at the bottom.
        ("blocks + flat chain", prog(&format!("{} x = {flat} {}", "{".repeat(n - 2), "}".repeat(n - 2))), below),
        // Past the limits: must be a clean nesting error, not a crash.
        ("blocks over limit", prog(&format!("{} x += 1 {}", "{".repeat(n + 10), "}".repeat(n + 10))), over),
        (
            "else-if over limit",
            prog(&format!(" if x == 0 {{ x = 0 }}{}", (1..n + 10).map(|i| format!(" else if x == {i} {{ x += 1 }}")).collect::<String>())),
            over,
        ),
        ("expr over limit", prog(&format!(" x = {}", vec!["x"; h + 20].join(" + "))), over),
        ("parens over limit", prog(&format!(" x = {}x{}", "(".repeat(n + 10), ")".repeat(n + 10))), over),
    ];
    // Constant folding recursion: a tall constant expression at package scope.
    v.push(("const chain", format!("{HDR}C :: {}\nmain :: proc() {{ printf(\"%lld\\n\", i64(C)) }}\n", vec!["1"; h].join(" + ")), below));
    v
}

#[test]
fn frontend_worst_cases_fit_the_stack() {
    let stack = std::env::var("VILI_STACK_PROBE_MIB").ok().and_then(|s| s.parse::<usize>().ok()).map_or(vili::FRONTEND_STACK, |m| m << 20);
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(|| {
            // Statements and blocks nest inside `main`'s body, hence the margins; a `for` loop
            // counts two levels upstream (48 nested loops reach the limit, as the official
            // compiler reports), so the "must compile" depth is half the limit. A flat chain
            // `x + x + ...` counts one level per operator upstream too (about 98 operands).
            let shallow = NESTING_LIMIT as usize / 2 - 5;
            // The "over limit" cases are over Vili's own limits only in the deep pass.
            let upstream = worst_cases(shallow, shallow, Expect::Compiles).into_iter().filter(|c| c.2 != Expect::NestingError);
            let own = worst_cases(MAX_NESTING as usize - 5, MAX_EXPR_HEIGHT as usize - 10, Expect::CompilesOrNestingError);
            for (name, src, ok) in upstream.into_iter().chain(own) {
                let r = (|| {
                    let ast = vili::parser::parse_file(&src).map_err(|d| d.msg)?;
                    let mut ck = vili::check::check(&ast).map_err(|d| d.msg)?;
                    let m = vili::lower::lower(&ast, &mut ck).map_err(|d| d.msg)?;
                    oir::verify::verify_module(&m).map_err(|e| e[0].msg.clone())?;
                    let _ = oir::print::module_str(&m);
                    Ok::<(), String>(())
                })();
                let nesting = |e: &str| e.contains("nesting deeper") || e.contains("nested too deeply");
                match (ok, r) {
                    (Expect::Compiles, Err(e)) => panic!("{name}: expected to compile, got {e}"),
                    (Expect::NestingError, Ok(())) => panic!("{name}: expected a nesting error"),
                    (Expect::NestingError | Expect::CompilesOrNestingError, Err(e)) => assert!(nesting(&e), "{name}: {e}"),
                    (_, Ok(())) => {}
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
