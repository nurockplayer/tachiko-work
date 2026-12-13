use std::cell::Cell;
thread_local! {
    static BUILDS: Cell<usize> = const { Cell::new(0) };
}
pub(super) fn record_build() {
    BUILDS.with(|count| count.set(count.get().saturating_add(1)));
}
pub(super) fn builds() -> usize {
    BUILDS.with(Cell::get)
}
