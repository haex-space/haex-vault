//! Needs a camera: run with `cargo test link_camera::capture -- --ignored`.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use v4l::buffer::Metadata;

use super::*;

/// The driver's queue as `v4l`'s memory-mapped stream uses it: `next` queues the buffer it took
/// out last and waits; a buffer that is queued already is refused with `EINVAL`.
#[derive(Default)]
struct SlowCamera {
    queued: HashSet<usize>,
    last: usize,
    started: bool,
    /// How many waits still run out.
    stalls: u32,
    meta: Metadata,
}

impl CaptureBuffers for SlowCamera {
    type Item = [u8];

    fn start(&mut self) -> io::Result<()> {
        self.started = true;
        Ok(())
    }

    fn stop(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> CaptureStream<'a> for SlowCamera {
    fn queue(&mut self, index: usize) -> io::Result<()> {
        if self.queued.insert(index) {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(22))
        }
    }

    fn dequeue(&mut self) -> io::Result<usize> {
        if self.stalls > 0 {
            self.stalls -= 1;
            return Err(io::Error::new(io::ErrorKind::TimedOut, "VIDIOC_DQBUF"));
        }
        let index = *self.queued.iter().min().expect("a queued buffer");
        self.queued.remove(&index);
        self.last = index;
        Ok(index)
    }

    fn next(&'a mut self) -> io::Result<(&'a [u8], &'a Metadata)> {
        if self.started {
            self.queue(self.last)?;
        } else {
            for index in 0..BUFFERS as usize {
                self.queue(index)?;
            }
            self.start()?;
        }
        self.dequeue()?;
        self.meta.bytesused = 2;
        Ok((&[0xFF, 0xD8], &self.meta))
    }
}

#[test]
fn pictures_keep_coming_after_waits_that_ran_out() {
    let mut source = CaptureSource {
        stream: SlowCamera {
            stalls: 2,
            ..SlowCamera::default()
        },
        waiting: false,
    };

    let pictures: Vec<usize> = (0..5)
        .map(|_| source.next_frame().expect("no camera failure").len())
        .collect();

    assert_eq!(pictures, [0, 0, 0, 2, 2]);
}

#[test]
#[ignore = "needs a camera"]
fn a_real_camera_keeps_delivering_new_pictures() {
    let device = find_camera().expect("a camera");
    let mut source = start(&device).expect("the camera starts");
    let begun = Instant::now();
    let mut pictures = HashSet::new();
    let mut count = 0;

    while begun.elapsed() < Duration::from_secs(3) {
        let jpeg = source.next_frame().expect("a picture");
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "a JPEG starts with its marker");
        pictures.insert(jpeg);
        count += 1;
    }

    // About 30 pictures a second, and a live camera never gives the same bytes twice.
    assert!(count >= 45, "only {count} pictures in 3 s");
    assert!(
        pictures.len() * 10 >= count * 9,
        "{} distinct of {count}",
        pictures.len()
    );
}

#[test]
fn a_wait_that_ran_out_is_no_error_of_the_camera() {
    assert!(is_timeout(&io::Error::new(
        io::ErrorKind::TimedOut,
        "VIDIOC_DQBUF"
    )));
    assert!(!is_timeout(&io::Error::from_raw_os_error(19)));
}
