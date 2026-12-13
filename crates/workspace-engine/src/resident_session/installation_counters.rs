use std::cell::Cell;

thread_local! {
    static PREPARED_INSTALLATIONS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn record_prepared_installation() {
    PREPARED_INSTALLATIONS.with(|count| count.set(count.get() + 1));
}

pub(crate) fn prepared_installations() -> usize {
    PREPARED_INSTALLATIONS.with(Cell::get)
}
