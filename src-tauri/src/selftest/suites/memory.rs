//! The suite `memory`: what the memory of the app does around a big read (spec 111 R6, spec 109
//! SC-001: it grows by less than 64 MiB however big the file).
//!
//! The result is a measurement: it counts for or against the target only on a reference device
//! (spec 111 R15). A device that does not report the memory of its own process, or has too little
//! free space for the file, gets an outcome that says so.

use std::time::Duration;

use sysinfo::{Pid, ProcessesToUpdate, System};
use tokio::io::AsyncReadExt;

use super::files::{too_little_space, write_pattern_cancellable, CancelOnDrop, Scratch};
use super::{Env, FreeBytes};
use crate::files::streaming::StreamingSource;
use crate::files::streaming_open::OpenFileSource;
use crate::selftest::suite::{Check, Outcome, Progress, Suite};
use std::path::PathBuf;

const MIB: u64 = 1024 * 1024;
/// The growth of the memory of the app that spec 109 allows, in MiB.
pub const GROWTH_TARGET_MIB: f64 = 64.0;
/// How much of the file one read takes.
const PART: usize = 1024 * 1024;

/// The resident memory of this process in bytes, `None` when the system does not say.
pub fn resident_bytes(system: &mut System) -> Option<u64> {
    let pid = Pid::from_u32(std::process::id());
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    system.process(pid).map(sysinfo::Process::memory)
}

fn failed(tried: &str, seen: impl Into<String>) -> Outcome {
    Outcome::Failed {
        tried: tried.to_owned(),
        seen: seen.into(),
    }
}

async fn growth(scratch: PathBuf, size: u64, free_bytes: FreeBytes, progress: Progress) -> Outcome {
    const TRIED: &str = "read a big file in parts and watched the memory of the app";
    if let Some(reason) = too_little_space(&free_bytes, &scratch, size) {
        return Outcome::Skipped { reason };
    }
    let mut system = System::new();
    let Some(before) = resident_bytes(&mut system) else {
        return Outcome::NotApplicable {
            reason: "the system does not report the memory of this process".to_owned(),
        };
    };
    let scratch = match Scratch::new(&scratch, "memory") {
        Ok(scratch) => scratch,
        Err(error) => return failed(TRIED, format!("could not make the folder: {error}")),
    };
    let path = scratch.path().join("big.bin");
    progress.step(format!("writing {} MiB", size / MIB));
    let (cancel_guard, cancelled) = CancelOnDrop::new();
    let target = path.clone();
    let _scratch = match tokio::task::spawn_blocking(move || {
        write_pattern_cancellable(&target, size, &cancelled).map(|()| scratch)
    })
    .await
    {
        Ok(Ok(scratch)) => scratch,
        Ok(Err(error)) => return failed(TRIED, format!("could not write the file: {error}")),
        Err(error) => return failed(TRIED, format!("the check stopped: {error}")),
    };
    drop(cancel_guard);
    let source = match std::fs::File::open(&path)
        .and_then(|file| OpenFileSource::new(file, "application/octet-stream"))
    {
        Ok(source) => source,
        Err(error) => return failed(TRIED, format!("could not open the file: {error}")),
    };
    // The baseline is taken after the file exists: writing it may have grown the page cache that
    // some systems count, and the question is what the read adds.
    let baseline = resident_bytes(&mut system).unwrap_or(before);
    let mut reader = match source.open_range(0, size).await {
        Ok(reader) => reader,
        Err(error) => return failed(TRIED, format!("could not open the range: {error}")),
    };
    let (mut read, mut peak, mut buffer) = (0u64, baseline, vec![0u8; PART]);
    while read < size {
        progress.step(format!("read {} of {} MiB", read / MIB, size / MIB));
        match reader.read(&mut buffer).await {
            Ok(0) => {
                return failed(
                    TRIED,
                    format!("the file ended after {read} of {size} bytes"),
                );
            }
            Ok(count) => read += count as u64,
            Err(error) => return failed(TRIED, format!("could not read at {read}: {error}")),
        }
        if (read / PART as u64).is_multiple_of(16) {
            peak = peak.max(resident_bytes(&mut system).unwrap_or(baseline));
        }
    }
    peak = peak.max(resident_bytes(&mut system).unwrap_or(baseline));
    Outcome::Measurement {
        value: peak.saturating_sub(baseline) as f64 / MIB as f64,
        unit: "MiB".to_owned(),
        target: Some(GROWTH_TARGET_MIB),
    }
}

/// The suite; its file is made under `env.scratch`.
pub fn suite(env: &Env) -> Suite {
    let (scratch, size, free_bytes) = (
        env.scratch.clone(),
        env.big_file_bytes,
        env.free_bytes.clone(),
    );
    Suite {
        id: "memory",
        checks: vec![Check {
            id: "memory.read_growth",
            name: "Memory growth while reading a big file",
            depends_on: &[],
            deadline: Duration::from_secs(180),
            run: Box::new(move |progress| {
                Box::pin(growth(scratch.clone(), size, free_bytes.clone(), progress))
            }),
        }],
    }
}
