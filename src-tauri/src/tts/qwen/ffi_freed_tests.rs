use std::cell::RefCell;

thread_local! {
    static NAMES: RefCell<Option<Vec<&'static str>>> = const { RefCell::new(None) };
}

/// Notes `name` and returns `true` while recording.
pub(super) fn note(name: &'static str) -> bool {
    NAMES.with(|names| match &mut *names.borrow_mut() {
        Some(names) => {
            names.push(name);
            true
        }
        None => false,
    })
}

/// Runs `f` with recording on and returns what was freed, in order.
pub(super) fn recorded(f: impl FnOnce()) -> Vec<&'static str> {
    NAMES.with(|names| *names.borrow_mut() = Some(Vec::new()));
    f();
    NAMES.with(|names| names.borrow_mut().take().unwrap_or_default())
}
