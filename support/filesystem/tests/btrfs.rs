#![cfg(target_os = "linux")]

use diff_dirs_test_filesystem::{Availability, Compression, LoopBtrfsBuilder, tiny_fixture};
use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;

fn smoke(compression: Compression) {
    let rig = match LoopBtrfsBuilder::new("clone-smoke")
        .compression(compression)
        .create()
        .unwrap()
    {
        Availability::Ready(rig) => rig,
        Availability::Skipped(reason) => {
            eprintln!("SKIP loop Btrfs {compression:?}: {reason}");
            return;
        }
    };
    let scratch = rig.root().parent().unwrap().to_owned();
    let files = tiny_fixture(&rig.root().join("fixture")).unwrap();
    assert_eq!(files.len(), 26);
    let source = File::open(&files[0]).unwrap();
    let destination_path = rig.root().join("cloned");
    let destination = File::create(&destination_path).unwrap();
    rustix::fs::ioctl_ficlone(&destination, &source).unwrap();
    destination.sync_all().unwrap();
    assert_ne!(
        source.metadata().unwrap().ino(),
        destination.metadata().unwrap().ino()
    );
    assert_eq!(destination.metadata().unwrap().nlink(), 1);
    assert_eq!(
        fs::read(&files[0]).unwrap(),
        fs::read(&destination_path).unwrap()
    );
    // A receiver write must not change the donor.
    fs::write(&destination_path, b"private receiver").unwrap();
    assert_ne!(
        fs::read(&files[0]).unwrap(),
        fs::read(&destination_path).unwrap()
    );
    drop((source, destination));
    rig.close().unwrap();
    assert!(!scratch.exists());
}

#[test]
fn uncompressed_ficlone() {
    smoke(Compression::None);
}

#[test]
fn zstd_ficlone() {
    smoke(Compression::Zstd3);
}
