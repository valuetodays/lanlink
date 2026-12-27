//! CI-only timing for a single successful send. Never collect command or message data.
use std::cell::RefCell;
use std::io::{self, Write};
use std::time::Instant;

thread_local! {
    static MARKS: RefCell<Vec<(&'static str, Instant)>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn mark(stage: &'static str) {
    MARKS.with_borrow_mut(|marks| marks.push((stage, Instant::now())));
}

pub(super) fn report(mut start: Instant, err: &mut impl Write) -> io::Result<()> {
    MARKS.with_borrow(|marks| {
        if marks.is_empty() {
            return Ok(());
        }
        let end = Instant::now();
        write!(err, "P03.05C")?;
        for &(stage, at) in marks {
            write!(err, " {stage}={}", (at - start).as_nanos())?;
            start = at;
        }
        writeln!(err, " finish={}", (end - start).as_nanos())
    })
}
