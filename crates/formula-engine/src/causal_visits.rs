use std::cell::Cell;

thread_local! {
    static VISITS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn record() {
    VISITS.with(|visits| visits.set(visits.get() + 1));
}

pub(super) fn take() -> usize {
    VISITS.with(|visits| visits.replace(0))
}
