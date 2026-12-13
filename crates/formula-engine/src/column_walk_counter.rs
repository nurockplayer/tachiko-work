use std::cell::Cell;

thread_local! {
    static WALKS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn record() {
    WALKS.with(|walks| walks.set(walks.get() + 1));
}

pub(crate) fn take() -> usize {
    WALKS.with(|walks| walks.replace(0))
}
