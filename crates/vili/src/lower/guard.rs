//! Fallible lowering (M4 preparation item). The checker accepts only what the lowering can
//! translate, so a lowering failure is a mismatch between the two. It must still not crash
//! the compiler:
//! * the construct being lowered (its source position) is tracked as lowering descends;
//! * a construct the lowering has no translation for is refused with a positioned
//!   diagnostic ([`fail`]); lowering continues with a placeholder value and the module is
//!   discarded;
//! * any other broken invariant (an internal `panic!`/`unreachable!`/`expect`) is caught
//!   at the lowering boundary ([`guarded`]) and reported as a positioned
//!   `[internal-error]` diagnostic instead of a Rust panic.
//!
//! The state is per thread (lowering one program is single-threaded; tools may lower
//! several programs on different threads).

use crate::source::{Category, Diag, Span};
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

thread_local! {
    /// Source offset of the construct being lowered.
    static AT: Cell<u32> = const { Cell::new(0) };
    /// Whether this thread is inside [`guarded`] (the panic hook stays quiet).
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// The first refusal recorded by [`fail`].
    static FAILED: RefCell<Option<Diag>> = const { RefCell::new(None) };
    /// The message of a panic caught by [`guarded`].
    static PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Enter a construct at source offset `lo`; returns the previous position for [`leave`].
pub(super) fn enter(lo: u32) -> u32 {
    AT.replace(lo)
}

pub(super) fn leave(prev: u32) {
    AT.set(prev);
}

/// Refuse the construct at `lo`. Only the first refusal is reported.
pub(super) fn fail(lo: u32, msg: String) {
    FAILED.with_borrow_mut(|f| {
        if f.is_none() {
            *f = Some(Diag::new(Span { lo, hi: lo }, Category::Unsupported, msg));
        }
    });
}

/// Run a lowering, turning a refusal or an internal panic into a diagnostic.
pub(super) fn guarded<T>(run: impl FnOnce() -> T) -> Result<T, Diag> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if ACTIVE.get() {
                let what = info.payload_as_str().unwrap_or("panic");
                let loc = info.location().map(|l| format!(" [{}:{}]", l.file(), l.line())).unwrap_or_default();
                PANIC.set(Some(format!("{what}{loc}")));
            } else {
                prev(info);
            }
        }));
    });
    let was_active = ACTIVE.replace(true);
    AT.set(0);
    FAILED.set(None);
    PANIC.set(None);
    let r = catch_unwind(AssertUnwindSafe(run));
    ACTIVE.set(was_active);
    match r {
        Ok(v) => match FAILED.take() {
            Some(d) => Err(d),
            None => Ok(v),
        },
        Err(_) => {
            let lo = AT.get();
            let msg = PANIC.take().unwrap_or_else(|| "panic".into());
            Err(Diag::new(Span { lo, hi: lo }, Category::Internal, format!("internal compiler error while lowering this construct: {msg}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_becomes_a_positioned_diagnostic() {
        let r: Result<(), Diag> = guarded(|| {
            enter(42);
            panic!("broken invariant");
        });
        let d = r.unwrap_err();
        assert_eq!((d.span.lo, d.cat), (42, Category::Internal));
        assert!(d.msg.contains("broken invariant"), "{}", d.msg);
        // The hook is quiet only inside `guarded`; the thread is usable afterwards.
        assert_eq!(guarded(|| 7).unwrap(), 7);
    }

    #[test]
    fn the_first_refusal_is_reported() {
        let r = guarded(|| {
            fail(5, "first".into());
            fail(9, "second".into());
            1
        });
        let d = r.unwrap_err();
        assert_eq!((d.span.lo, d.cat, d.msg.as_str()), (5, Category::Unsupported, "first"));
        assert_eq!(guarded(|| 2).unwrap(), 2);
    }
}
