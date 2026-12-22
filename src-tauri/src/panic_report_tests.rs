use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use super::install_with;

#[test]
fn a_panic_in_a_spawned_thread_is_logged_and_announced() {
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let announced = Arc::new(AtomicUsize::new(0));
    install_with(
        {
            let lines = Arc::clone(&lines);
            move |line| lines.lock().unwrap().push(line.to_owned())
        },
        {
            let announced = Arc::clone(&announced);
            move || {
                announced.fetch_add(1, Ordering::SeqCst);
            }
        },
    );

    let result = thread::spawn(|| panic!("panic-report-marker")).join();

    assert!(result.is_err());
    let lines = lines.lock().unwrap();
    let line = lines
        .iter()
        .find(|line| line.contains("panic-report-marker"))
        .expect("the panic reaches the log");
    assert!(line.contains("panic_report_tests.rs"), "{line}");
    assert!(announced.load(Ordering::SeqCst) >= 1);
}

#[test]
fn a_logger_that_panics_neither_recurses_nor_blocks_later_panics() {
    install_with(|_| panic!("the logger itself broke"), || {});

    let first = thread::spawn(|| panic!("panic-report-first")).join();
    let second = thread::spawn(|| panic!("panic-report-second")).join();

    assert!(first.is_err());
    assert!(second.is_err());
}
