use std::cell::Cell;

thread_local! {
    static FILLS: Cell<usize> = const { Cell::new(0) };
    static HITS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn record_fill() {
    FILLS.with(|count| count.set(count.get().saturating_add(1)));
}

pub(super) fn record_hit() {
    HITS.with(|count| count.set(count.get().saturating_add(1)));
}

pub(super) fn fills() -> usize {
    FILLS.with(Cell::get)
}

pub(super) fn hits() -> usize {
    HITS.with(Cell::get)
}
