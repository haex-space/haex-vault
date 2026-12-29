use std::path::Path;

use super::{first_usable, select_disks, DeviceDiskCapacity, DiskPlatform, MountedDisk};

fn mount<'a>(name: &str, mount_point: &'a str, total_bytes: u64) -> MountedDisk<'a> {
    MountedDisk {
        name: name.to_owned(),
        mount_point: Path::new(mount_point),
        total_bytes,
    }
}

fn disk(name: Option<&str>, total_bytes: u64) -> DeviceDiskCapacity {
    DeviceDiskCapacity {
        name: name.map(str::to_owned),
        total_bytes,
    }
}

#[test]
fn linux_names_a_device_once_and_leaves_out_what_is_not_a_disk() {
    let disks = select_disks(
        DiskPlatform::Linux,
        [
            mount("/dev/nvme0n1p2", "/", 100),
            mount("/dev/nvme0n1p2", "/home", 100),
            mount("/dev/nvme0n1p1", "/boot", 10),
            mount("anna@server:/srv", "/home/anna/srv", 50),
            mount("overlay", "/var/lib/docker/overlay2/x/merged", 100),
            mount("/dev/fuse", "/mnt/portal", 5),
            mount("/dev/loop0", "/mnt/image", 5),
            mount("/dev/sda1", "/mnt/empty", 0),
        ],
    );

    assert_eq!(
        disks,
        [
            disk(Some("/dev/nvme0n1p2"), 100),
            disk(Some("/dev/nvme0n1p1"), 10)
        ]
    );
}

#[test]
fn linux_keeps_a_root_without_a_block_device() {
    let disks = select_disks(
        DiskPlatform::Linux,
        [
            mount("rpool/root", "/", 100),
            mount("rpool/home", "/home", 100),
        ],
    );

    assert_eq!(disks, [disk(Some("rpool/root"), 100)]);
}

#[test]
fn android_shows_the_data_partition_alone_and_without_a_name() {
    let disks = select_disks(
        DiskPlatform::Android,
        [
            mount("/dev/block/dm-3", "/", 3),
            mount("/dev/block/loop8", "/apex/com.android.art", 1),
            mount("/dev/block/dm-41", "/data", 200),
            mount("/dev/fuse", "/storage/emulated", 200),
        ],
    );

    assert_eq!(disks, [disk(None, 200)]);
}

#[test]
fn windows_keeps_volumes_that_share_a_label() {
    let disks = select_disks(
        DiskPlatform::Windows,
        [mount("Data", "D:\\", 100), mount("Data", "E:\\", 100)],
    );

    assert_eq!(disks.len(), 2);
}

#[test]
fn apple_names_a_volume_once() {
    let disks = select_disks(
        DiskPlatform::Apple,
        [
            mount("Macintosh HD", "/", 100),
            mount("Macintosh HD", "/System/Volumes/Data", 100),
        ],
    );

    assert_eq!(disks, [disk(Some("Macintosh HD"), 100)]);
}

#[test]
fn a_blank_value_falls_through_to_the_next_one() {
    let value =
        |candidates: [Option<&str>; 2]| first_usable(candidates.map(|c| c.map(str::to_owned)));

    assert_eq!(
        value([Some("  "), Some("plasma")]),
        Some("plasma".to_owned())
    );
    assert_eq!(value([None, Some(" GNOME ")]), Some("GNOME".to_owned()));
    assert_eq!(value([Some(""), None]), None);
}
