//! Tests for the source that holds an open file (spec 109 research R2, FR-015): the size is the one
//! read at opening, ranges are read by position, and what happens to the name afterwards does
//! not change what is read.

// The tests make and change files directly.
#![allow(clippy::disallowed_methods)]

use std::io::Write;

use tokio::io::AsyncReadExt;

use super::*;

fn open(content: &[u8]) -> (OpenFileSource, std::path::PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rom.bin");
    std::fs::write(&path, content).unwrap();
    let source = OpenFileSource::new(std::fs::File::open(&path).unwrap(), "video/mp4").unwrap();
    (source, path, dir)
}

async fn read(source: &OpenFileSource, start: u64, len: u64) -> Vec<u8> {
    let mut reader = source.open_range(start, len).await.unwrap();
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).await.unwrap();
    bytes
}

#[tokio::test]
async fn the_size_and_the_type_are_the_ones_given() {
    let (source, _path, _dir) = open(b"0123456789");
    assert_eq!(source.size().await.unwrap(), 10);
    assert_eq!(source.content_type(), "video/mp4");
}

#[tokio::test]
async fn ranges_at_the_end_then_at_the_start_return_the_right_bytes() {
    let (source, _path, _dir) = open(b"0123456789");
    assert_eq!(read(&source, 6, 4).await, b"6789");
    assert_eq!(read(&source, 0, 3).await, b"012");
    assert_eq!(read(&source, 0, 10).await, b"0123456789");
}

#[tokio::test]
async fn a_range_behind_the_size_is_empty_and_one_past_it_is_cut() {
    let (source, _path, _dir) = open(b"0123456789");
    assert_eq!(read(&source, 10, 5).await, b"");
    assert_eq!(read(&source, 400, 5).await, b"");
    assert_eq!(read(&source, 8, 100).await, b"89");
    assert_eq!(read(&source, 3, 0).await, b"");
}

#[tokio::test]
async fn a_zero_byte_file_reads_as_empty() {
    let (source, _path, _dir) = open(b"");
    assert_eq!(source.size().await.unwrap(), 0);
    assert_eq!(read(&source, 0, 100).await, b"");
}

#[tokio::test]
async fn two_ranges_read_side_by_side_do_not_disturb_each_other() {
    let content: Vec<u8> = (0..=255u8)
        .cycle()
        .take(6 * crate::files::media::server::CHUNK)
        .collect();
    let (source, _path, _dir) = open(&content);
    let mut first = source.open_range(0, 1_000_000).await.unwrap();
    let mut second = source.open_range(500_000, 1_000_000).await.unwrap();
    let (mut one, mut two) = (Vec::new(), Vec::new());
    let mut piece = [0u8; 70_000];
    loop {
        let a = first.read(&mut piece).await.unwrap();
        one.extend_from_slice(&piece[..a]);
        let b = second.read(&mut piece).await.unwrap();
        two.extend_from_slice(&piece[..b]);
        if a == 0 && b == 0 {
            break;
        }
    }
    assert_eq!(one, content[..1_000_000]);
    assert_eq!(two, content[500_000..1_500_000]);
}

#[tokio::test]
async fn the_size_stays_when_the_file_grows_and_the_extra_bytes_are_never_served() {
    let (source, path, _dir) = open(b"0123456789");
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    file.write_all(b"ABCDEF").unwrap();
    drop(file);
    assert_eq!(source.size().await.unwrap(), 10);
    assert_eq!(read(&source, 0, 100).await, b"0123456789");
    assert_eq!(read(&source, 10, 100).await, b"");
}

#[tokio::test]
async fn a_file_that_shrinks_serves_what_remains_and_then_fails() {
    let (source, path, _dir) = open(b"0123456789");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(4)
        .unwrap();
    assert_eq!(source.size().await.unwrap(), 10);
    let mut reader = source.open_range(0, 10).await.unwrap();
    let mut bytes = Vec::new();
    let error = reader.read_to_end(&mut bytes).await.unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
    // A part that still exists is read as before.
    assert_eq!(read(&source, 0, 4).await, b"0123");
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_deleted_from_its_folder_stays_readable() {
    let (source, path, _dir) = open(b"0123456789");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(read(&source, 2, 3).await, b"234");
}

#[cfg(unix)]
#[tokio::test]
async fn another_file_put_in_its_place_does_not_change_what_is_read() {
    let (source, path, dir) = open(b"AAAAAAAAAA");
    std::fs::write(dir.path().join("other.bin"), b"BBBBBBBBBB").unwrap();
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(dir.path().join("other.bin"), &path).unwrap();
    assert_eq!(read(&source, 0, 10).await, b"AAAAAAAAAA");
}

#[cfg(unix)]
#[tokio::test]
async fn a_position_past_four_gib_is_read_correctly() {
    use std::os::unix::fs::FileExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.bin");
    let file = std::fs::File::create(&path).unwrap();
    let size = 5u64 * 1024 * 1024 * 1024;
    // A file system that cannot hold a sparse file this size skips the test.
    if file.set_len(size).is_err() {
        return;
    }
    file.write_all_at(b"marker", size - 6).unwrap();
    let source = OpenFileSource::new(std::fs::File::open(&path).unwrap(), "x/y").unwrap();
    assert_eq!(source.size().await.unwrap(), size);
    assert_eq!(read(&source, size - 6, 6).await, b"marker");
    assert_eq!(read(&source, 4_294_967_296, 4).await, [0u8; 4]);
}

#[cfg(unix)]
#[test]
fn a_folder_and_a_device_are_refused_at_construction() {
    let dir = tempfile::tempdir().unwrap();
    for path in [dir.path(), std::path::Path::new("/dev/null")] {
        let error = OpenFileSource::new(std::fs::File::open(path).unwrap(), "x/y")
            .err()
            .unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput, "{path:?}");
    }
}
