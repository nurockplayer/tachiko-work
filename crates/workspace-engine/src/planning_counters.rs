use std::cell::Cell;

thread_local! {
    static DOCUMENT_CLONES: Cell<usize> = const { Cell::new(0) };
    static STRUCTURE_PREFLIGHTS: Cell<usize> = const { Cell::new(0) };
    static ADDRESS_INDEX_BUILDS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn cross_check<T>(check: impl FnOnce() -> T) -> T {
    let saved_0 = DOCUMENT_CLONES.with(Cell::get);
    let saved_1 = STRUCTURE_PREFLIGHTS.with(Cell::get);
    let saved_2 = ADDRESS_INDEX_BUILDS.with(Cell::get);
    let result = check();
    DOCUMENT_CLONES.with(|count| count.set(saved_0));
    STRUCTURE_PREFLIGHTS.with(|count| count.set(saved_1));
    ADDRESS_INDEX_BUILDS.with(|count| count.set(saved_2));
    result
}

pub(crate) fn reset() {
    DOCUMENT_CLONES.with(|count| count.set(0));
    STRUCTURE_PREFLIGHTS.with(|count| count.set(0));
    ADDRESS_INDEX_BUILDS.with(|count| count.set(0));
}

pub(crate) fn record_document_clone() {
    DOCUMENT_CLONES.with(|count| count.set(count.get() + 1));
}

pub(crate) fn record_structure_preflight() {
    STRUCTURE_PREFLIGHTS.with(|count| count.set(count.get() + 1));
}

pub(crate) fn record_address_index_build() {
    ADDRESS_INDEX_BUILDS.with(|count| count.set(count.get() + 1));
}

/// Return `(document clones, structure preflights, address-index builds)`
/// since the last [`reset`].
pub(crate) fn counts() -> (usize, usize, usize) {
    (
        DOCUMENT_CLONES.with(Cell::get),
        STRUCTURE_PREFLIGHTS.with(Cell::get),
        ADDRESS_INDEX_BUILDS.with(Cell::get),
    )
}
