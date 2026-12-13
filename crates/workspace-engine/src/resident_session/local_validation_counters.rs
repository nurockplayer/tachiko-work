use std::cell::Cell;

thread_local! {
    static LOCAL_REPORTS: Cell<usize> = const { Cell::new(0) };
    static FULL_REPORTS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn reset() {
    LOCAL_REPORTS.with(|count| count.set(0));
    FULL_REPORTS.with(|count| count.set(0));
}

pub(crate) fn record_local() {
    LOCAL_REPORTS.with(|count| count.set(count.get() + 1));
}

pub(crate) fn record_full() {
    FULL_REPORTS.with(|count| count.set(count.get() + 1));
}

/// Return `(local reports, full reports)` since the last [`reset`].
pub(crate) fn counts() -> (usize, usize) {
    (LOCAL_REPORTS.with(Cell::get), FULL_REPORTS.with(Cell::get))
}
