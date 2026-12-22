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
    log: impl Fn(&str) + Send + 'static,
    announce: impl Fn() + Send + 'static,
) -> RestoreHook {
    RestoreHook {
        previous: install_with(log, announce),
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

    let line = lines
        .lock()
        .unwrap()
        .iter()
        .find(|line| line.contains("panic-report-marker"))
        .cloned();
    let count = announced.load(Ordering::SeqCst);
    drop(_restore);
    assert!(result.is_err());
    let line = line.expect("the panic reaches the log");
    assert!(line.contains("panic_report_tests.rs"), "{line}");
    assert!(count >= 1);
}

#[test]
fn a_logger_that_panics_neither_recurses_nor_blocks_later_panics() {
    let serial = HOOK_LOCK.lock().unwrap();
    let _restore = install_test_hook(serial, |_| panic!("the logger itself broke"), || {});
    let installed = _restore.previous.is_some();

    let first = thread::spawn(|| panic!("panic-report-first")).join();
    let second = thread::spawn(|| panic!("panic-report-second")).join();

    drop(_restore);
    assert!(installed, "the test panic hook should install");
    assert!(first.is_err());
    assert!(second.is_err());
}
