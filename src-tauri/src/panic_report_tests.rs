use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use super::{install_with, Hook};

static HOOK_LOCK: Mutex<()> = Mutex::new(());

struct RestoreHook {
    previous: Option<Hook>,
    _serial: MutexGuard<'static, ()>,
}

impl Drop for RestoreHook {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            std::panic::set_hook(previous);
        }
    }
}

fn install_test_hook(
    _serial: MutexGuard<'static, ()>,
    log: impl Fn(&str, &str) -> bool + Send + 'static,
    announce: impl Fn(bool) + Send + 'static,
) -> RestoreHook {
    RestoreHook {
        previous: install_with(|| Some("test-session".to_owned()), log, announce),
        _serial,
    }
}

#[test]
fn a_panic_in_a_spawned_thread_is_logged_and_announced() {
    let serial = HOOK_LOCK.lock().unwrap();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let announced = Arc::new(AtomicUsize::new(0));
    let _restore = install_test_hook(
        serial,
        {
            let lines = Arc::clone(&lines);
            move |_, line| {
                lines.lock().unwrap().push(line.to_owned());
                true
            }
        },
        {
            let announced = Arc::clone(&announced);
            move |recorded| {
                assert!(recorded);
                announced.fetch_add(1, Ordering::SeqCst);
            }
        },
    );

    let result = thread::spawn(|| panic!("panic-report-marker")).join();

    let line = lines
        .lock()
        .unwrap()
        .iter()
        .find(|line| line.contains("panic at"))
        .cloned();
    let count = announced.load(Ordering::SeqCst);
    drop(_restore);
    assert!(result.is_err());
    let line = line.expect("the panic reaches the log");
    assert!(line.contains("panic_report_tests.rs"), "{line}");
    assert!(!line.contains("panic-report-marker"), "{line}");
    assert!(count >= 1);
}

#[test]
fn a_logger_that_panics_neither_recurses_nor_blocks_later_panics() {
    let serial = HOOK_LOCK.lock().unwrap();
    let _restore = install_test_hook(
        serial,
        |_, _| panic!("the logger itself broke"),
        |_| {},
    );
    let installed = _restore.previous.is_some();

    let first = thread::spawn(|| panic!("panic-report-first")).join();
    let second = thread::spawn(|| panic!("panic-report-second")).join();

    drop(_restore);
    assert!(installed, "the test panic hook should install");
    assert!(first.is_err());
    assert!(second.is_err());
}
