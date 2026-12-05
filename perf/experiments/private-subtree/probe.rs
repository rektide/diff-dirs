use diff_dirs_transfer_sync::{Applier, CopyPolicy, Failure, Postcheck, Progress};
use diff_dirs_tree_inspect::{CheckError, Names, Visitor};
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::Instant;

type Binding =
    Applier<diff_dirs_transfer_sync::FullPolicy<diff_dirs_tree_inspect::NoCheck, diff_dirs_tree_inspect::NoScope, diff_dirs_transfer_sync::RemoveAll, Payload>>;

include!("private-subtree-mode.inc");

struct Payload {
    target: PathBuf,
    event: String,
}

impl Visitor for Payload {
    fn early(&self, names: &mut Names) -> Result<(), CheckError> {
        if names.is_root() {
            return Ok(());
        }
        for name in names.entries_mut() {
            if name.name() == "__excluded__" {
                name.preserve_tree();
            }
        }
        if names.dir() != Path::new("z-last") || self.event == "none" {
            return Ok(());
        }

        let visible = self.target.symlink_metadata().is_ok();
        let first = self.target.join("a-first/first").try_exists()?;
        let mut arenas = Vec::new();
        for entry in fs::read_dir(self.target.parent().unwrap())? {
            let entry = entry?;
            if entry.file_name().as_encoded_bytes().starts_with(b".diff-dirs-sync-") {
                arenas.push(entry.metadata()?.permissions().mode() & 0o777);
            }
        }
        println!("midpoint\t{visible}\t{first}\t{arenas:?}");
        match self.event.as_str() {
            "observe" => {}
            kind => {
                match kind {
                    "empty-dir" => fs::create_dir(&self.target)?,
                    "full-dir" => {
                        fs::create_dir(&self.target)?;
                        fs::write(self.target.join("sentinel"), b"keep")?;
                    }
                    "file" => fs::OpenOptions::new().write(true).create_new(true).open(&self.target)?.set_len(123)?,
                    "symlink" => symlink("nowhere", &self.target)?,
                    _ => return Err(io::Error::other("unknown event").into()),
                }
                println!("collider\t{}", self.target.symlink_metadata()?.ino());
            }
        }
        Ok(())
    }
}

fn show(result: Result<Progress, Failure>, ns: u128) {
    let (status, progress) = match result {
        Ok(progress) => ("ok", progress),
        Err(failure) => {
            let errno = failure.primary.cause.downcast_ref::<io::Error>().and_then(io::Error::raw_os_error);
            println!(
                "failure\t{:?}\t{:?}\t{}\t{}\t{}",
                errno,
                failure.primary.path,
                failure.planned,
                failure.secondary.len(),
                failure.primary
            );
            ("err", failure.completed)
        }
    };
    println!(
        "outcome\t{status}\t{ns}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        progress.files_reflinked,
        progress.bytes_reflinked,
        progress.files_copied,
        progress.bytes_copied,
        progress.symlinks_created,
        progress.directories_created,
        progress.directory_permissions_set,
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().expect("mode").into_string().unwrap();
    let source = PathBuf::from(args.next().expect("source"));
    let target = PathBuf::from(args.next().expect("target"));
    let event = args.next().map(|arg| arg.into_string().unwrap()).unwrap_or_else(|| "none".to_owned());
    assert!(args.next().is_none());

    let start = Instant::now();
    let result = Applier::new(source, &target, CopyPolicy::ReflinkRequired)
        .map(|binding| binding.with_postcheck(Postcheck::Mtime).visitor(Payload { target, event }))
        .and_then(|binding| install(&mode, &binding));
    show(result, start.elapsed().as_nanos());
}
