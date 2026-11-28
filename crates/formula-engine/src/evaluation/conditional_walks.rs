use std::cell::Cell;

thread_local! {
    static ROWS: Cell<usize> = const { Cell::new(0) };
    static CANDIDATE_WALKS: Cell<usize> = const { Cell::new(0) };
    static FULL_WALKS: Cell<usize> = const { Cell::new(0) };
    static BYPASS: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn record_row() {
    ROWS.with(|rows| rows.set(rows.get() + 1));
}

pub(super) fn record_walk(candidates: bool) {
    let walks = if candidates {
        &CANDIDATE_WALKS
    } else {
        &FULL_WALKS
    };
    walks.with(|walks| walks.set(walks.get() + 1));
}

/// The rows read since the last call, with the candidate and full walks.
pub(super) fn take() -> (usize, usize, usize) {
    (
        ROWS.with(|rows| rows.replace(0)),
        CANDIDATE_WALKS.with(|walks| walks.replace(0)),
        FULL_WALKS.with(|walks| walks.replace(0)),
    )
}

pub(super) fn bypass_caches() -> bool {
    BYPASS.with(Cell::get)
}

pub(super) fn set_bypass(bypass: bool) {
    BYPASS.with(|flag| flag.set(bypass));
}
