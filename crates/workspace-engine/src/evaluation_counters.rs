use std::cell::Cell;

thread_local! {
    static CANDIDATE_CALCULATIONS: Cell<usize> = const { Cell::new(0) };
    static BASE_CALCULATIONS: Cell<usize> = const { Cell::new(0) };
    static PREFLIGHT_RUNS: Cell<usize> = const { Cell::new(0) };
    static PREFLIGHT_PROJECTIONS: Cell<usize> = const { Cell::new(0) };
    static MEMO_BASE_COPIES: Cell<usize> = const { Cell::new(0) };
    static MEMO_EQUALITIES: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn cross_check<T>(check: impl FnOnce() -> T) -> T {
    let saved_0 = CANDIDATE_CALCULATIONS.with(Cell::get);
    let saved_1 = BASE_CALCULATIONS.with(Cell::get);
    let saved_2 = PREFLIGHT_RUNS.with(Cell::get);
    let saved_3 = PREFLIGHT_PROJECTIONS.with(Cell::get);
    let saved_4 = MEMO_BASE_COPIES.with(Cell::get);
    let saved_5 = MEMO_EQUALITIES.with(Cell::get);
    let result = check();
    CANDIDATE_CALCULATIONS.with(|count| count.set(saved_0));
    BASE_CALCULATIONS.with(|count| count.set(saved_1));
    PREFLIGHT_RUNS.with(|count| count.set(saved_2));
    PREFLIGHT_PROJECTIONS.with(|count| count.set(saved_3));
    MEMO_BASE_COPIES.with(|count| count.set(saved_4));
    MEMO_EQUALITIES.with(|count| count.set(saved_5));
    result
}

pub(crate) fn reset() {
    CANDIDATE_CALCULATIONS.with(|count| count.set(0));
    BASE_CALCULATIONS.with(|count| count.set(0));
    PREFLIGHT_RUNS.with(|count| count.set(0));
    PREFLIGHT_PROJECTIONS.with(|count| count.set(0));
    MEMO_BASE_COPIES.with(|count| count.set(0));
    MEMO_EQUALITIES.with(|count| count.set(0));
}

pub(crate) fn record_candidate_calculation() {
    CANDIDATE_CALCULATIONS.with(|count| count.set(count.get() + 1));
}

pub(crate) fn record_base_calculation() {
    BASE_CALCULATIONS.with(|count| count.set(count.get() + 1));
}

pub(crate) fn record_preflight_run() {
    PREFLIGHT_RUNS.with(|count| count.set(count.get() + 1));
}

pub(crate) fn record_preflight_projection() {
    PREFLIGHT_PROJECTIONS.with(|count| count.set(count.get() + 1));
}

pub(crate) fn counts() -> (usize, usize) {
    (
        CANDIDATE_CALCULATIONS.with(Cell::get),
        BASE_CALCULATIONS.with(Cell::get),
    )
}

/// Return `(preflight runs, projected formulas)` since the last [`reset`].
pub(crate) fn preflight_counts() -> (usize, usize) {
    (
        PREFLIGHT_RUNS.with(Cell::get),
        PREFLIGHT_PROJECTIONS.with(Cell::get),
    )
}

/// Record one memo base stored as a whole-document copy.
pub(crate) fn record_memo_base_copy() {
    MEMO_BASE_COPIES.with(|count| count.set(count.get() + 1));
}

/// Record one memo base compared by whole-document equality.
pub(crate) fn record_memo_equality() {
    MEMO_EQUALITIES.with(|count| count.set(count.get() + 1));
}

/// Return `(memo base copies, memo equalities)` since the last [`reset`].
pub(crate) fn memo_counts() -> (usize, usize) {
    (
        MEMO_BASE_COPIES.with(Cell::get),
        MEMO_EQUALITIES.with(Cell::get),
    )
}
