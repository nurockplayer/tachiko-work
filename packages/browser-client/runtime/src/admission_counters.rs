use std::cell::Cell;

thread_local! {
    static VALUE_DELTA_ADMISSIONS: Cell<usize> = const { Cell::new(0) };
    static FULL_WALK_ADMISSIONS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn record_value_delta() {
    VALUE_DELTA_ADMISSIONS.with(|count| count.set(count.get().saturating_add(1)));
}

pub(super) fn record_full_walk() {
    FULL_WALK_ADMISSIONS.with(|count| count.set(count.get().saturating_add(1)));
}

pub(super) fn value_delta_admissions() -> usize {
    VALUE_DELTA_ADMISSIONS.with(Cell::get)
}

pub(super) fn full_walk_admissions() -> usize {
    FULL_WALK_ADMISSIONS.with(Cell::get)
}
