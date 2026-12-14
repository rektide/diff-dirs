//! Policy-free physical filesystem primitives shared by `stream` and `listed`.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::path::Path;

use diff_dirs_tree_inspect::Kind;

use crate::{CopyPolicy, Failure, Postcheck, Progress, platform};

// Recording probe threaded through effect preparation. Feature-off this is a
// zero-sized always-inactive value compiled out of every boundary below.
#[derive(Clone, Copy)]
pub(crate) struct Phases<'a> {
    #[cfg(feature = "phase-diagnostics")]
    inner: Option<&'a diff_dirs_measure_phases::PhaseContext>,
    #[cfg(not(feature = "phase-diagnostics"))]
    _unused: std::marker::PhantomData<&'a ()>,
}

#[cfg(not(feature = "phase-diagnostics"))]
#[derive(Clone, Copy)]
pub(crate) struct PhaseClass;

#[cfg(feature = "phase-diagnostics")]
pub(crate) use diff_dirs_measure_phases::Class as PhaseClass;

impl<'a> Phases<'a> {
    #[cfg(not(feature = "phase-diagnostics"))]
    pub(crate) const NONE: Self = Self {
        _unused: std::marker::PhantomData,
    };
    #[cfg(feature = "phase-diagnostics")]
    pub(crate) const NONE: Self = Self { inner: None };

    #[allow(unused_variables)]
    pub(crate) fn operation<T, E>(&self, class: PhaseClass, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        #[cfg(feature = "phase-diagnostics")]
        if let Some(context) = self.inner {
            return context.operation(class, f);
        }
        #[cfg(not(feature = "phase-diagnostics"))]
        let _ = class;
        f()
    }
}

pub(crate) mod effect {
    use super::PhaseClass;
    #[cfg(not(feature = "phase-diagnostics"))]
    const INACTIVE: PhaseClass = PhaseClass;
    #[cfg(not(feature = "phase-diagnostics"))]
    macro_rules! inactive {
        ($($name:ident),* $(,)?) => { $(#[allow(dead_code)] pub(crate) const $name: PhaseClass = INACTIVE;)* };
    }
    #[cfg(feature = "phase-diagnostics")]
    macro_rules! inactive {
        ($($name:ident),* $(,)?) => { $(#[allow(dead_code)] pub(crate) const $name: PhaseClass = diff_dirs_measure_phases::Class::$name;)* };
    }
    inactive!(
        EFFECT_OPEN_OUTPUT,
        EFFECT_CLONE,
        EFFECT_COPY,
        EFFECT_TRUNCATE,
        EFFECT_SYMLINK,
        EFFECT_REMOVE_LEAF,
        EFFECT_REMOVE_DIRECTORY,
        EFFECT_SET_MTIME,
        EFFECT_SET_PERMISSIONS,
        EFFECT_CLONE_OR_COPY_BACKEND,
        OBSERVE_METADATA,
        OBSERVE_OPEN_SOURCE
    );
}

pub(crate) fn add_progress(result: &mut Result<Progress, Failure>, progress: Progress) {
    match result {
        Ok(done) => *done += progress,
        Err(f) => f.completed += progress,
    }
}

pub(crate) fn discard_private(mut result: Result<Progress, Failure>) -> Result<Progress, Failure> {
    match &mut result {
        Ok(p) => *p = Progress::default(),
        Err(f) => f.completed = Progress::default(),
    }
    result
}

/// Only listed retained acceptance calls this, after binding actual prepared
/// regular metadata and the manifest expectation. Caller owns stable trees.
pub(crate) fn conform_retained_executable(path: &Path, metadata: &Metadata, executable: bool, phases: Phases<'_>) -> Result<bool, Failure> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode();
        if (mode & 0o111 != 0) != executable {
            let mode = if executable { mode | 0o111 } else { mode & !0o111 };
            phases
                .operation(effect::EFFECT_SET_PERMISSIONS, || {
                    fs::set_permissions(path, fs::Permissions::from_mode(mode))
                })
                .map_err(|e| Failure::io("conform retained executable", path, e))?;
            return Ok(true);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, metadata, executable, phases);
        return Err(Failure::invalid("conform retained executable", path, "Unix executable expectation required"));
    }
    Ok(false)
}

pub(crate) struct PreparedLeaf {
    pub(crate) progress: Progress,
    _source: Option<File>,
    _output: Option<File>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_leaf_direct(
    from: &Path,
    kind: Kind,
    attributes: Option<&Metadata>,
    literal_link: Option<&Path>,
    staged: &Path,
    to: &Path,
    policy: CopyPolicy,
    postcheck: Postcheck,
    phases: Phases<'_>,
) -> Result<PreparedLeaf, Failure> {
    if kind == Kind::Symlink {
        phases
            .operation(effect::EFFECT_SYMLINK, || {
                platform::symlink(literal_link.expect("execution inputs checked"), staged, attributes)
            })
            .map_err(|e| Failure::io("prepare symlink", to, e))?;
        Ok(PreparedLeaf {
            progress: Progress {
                symlinks_created: 1,
                ..Progress::default()
            },
            _source: None,
            _output: None,
        })
    } else {
        prepare_file(
            from,
            staged,
            to,
            attributes.expect("execution inputs checked"),
            policy,
            postcheck,
            phases,
        )
    }
}

/// Only private, exclusively owned staging trees are recursively cleaned here.
pub(crate) fn remove_private_tree(path: &Path, phases: Phases<'_>) -> Result<(), Failure> {
    let metadata = fs::symlink_metadata(path).map_err(|e| Failure::io("inspect private removal", path, e))?;
    if !metadata.is_dir() {
        phases
            .operation(effect::EFFECT_REMOVE_LEAF, || {
                platform::remove_leaf(path, Kind::from_metadata(&metadata), Some(&metadata))
            })
            .map_err(|e| Failure::io("remove private leaf", path, e))?;
    } else {
        phases
            .operation(effect::EFFECT_SET_PERMISSIONS, || {
                fs::set_permissions(path, platform::writable(metadata.permissions(), true))
            })
            .map_err(|e| Failure::io("relax private directory", path, e))?;
        let mut names = fs::read_dir(path)
            .map_err(|e| Failure::io("read private directory", path, e))?
            .map(|e| e.map(|e| e.file_name()).map_err(|e| Failure::io("read private directory entry", path, e)))
            .collect::<Result<Vec<_>, _>>()?;
        names.sort_unstable_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
        for name in names {
            remove_private_tree(&path.join(name), phases)?;
        }
        phases
            .operation(effect::EFFECT_REMOVE_DIRECTORY, || fs::remove_dir(path))
            .map_err(|e| Failure::io("remove private directory", path, e))?;
    }
    Ok(())
}

fn preserve_file(output: &File, metadata: &Metadata, to: &Path, postcheck: Postcheck, phases: Phases<'_>) -> Result<(), Failure> {
    let modified = metadata.modified().expect("whole-batch execution inputs checked before effects");
    phases
        .operation(effect::EFFECT_SET_MTIME, || output.set_modified(modified))
        .map_err(|e| Failure::io("set file mtime", to, e))?;
    if postcheck == Postcheck::Mtime {
        let actual = phases
            .operation(effect::OBSERVE_METADATA, || output.metadata().and_then(|m| m.modified()))
            .map_err(|e| Failure::io("verify file mtime", to, e))?;
        if modified != actual {
            return Err(Failure::io(
                "verify file mtime",
                to,
                io::Error::new(io::ErrorKind::Unsupported, "target cannot represent exact source modification time"),
            ));
        }
    }
    phases
        .operation(effect::EFFECT_SET_PERMISSIONS, || output.set_permissions(metadata.permissions()))
        .map_err(|e| Failure::io("set file permissions", to, e))
}

fn prepare_file(
    from: &Path,
    staged: &Path,
    to: &Path,
    metadata: &Metadata,
    policy: CopyPolicy,
    postcheck: Postcheck,
    phases: Phases<'_>,
) -> Result<PreparedLeaf, Failure> {
    let (copied, source, output) = match policy {
        policy if policy == CopyPolicy::Copy || cfg!(target_os = "linux") => {
            let operation = if policy == CopyPolicy::Copy { "copy file" } else { "prepare reflink" };
            let mut source = phases
                .operation(effect::OBSERVE_OPEN_SOURCE, || File::open(from))
                .map_err(|e| Failure::io(operation, from, e))?;
            let mut output = phases
                .operation(effect::EFFECT_OPEN_OUTPUT, || {
                    OpenOptions::new().read(true).write(true).create_new(true).open(staged)
                })
                .map_err(|e| Failure::io("prepare file", to, e))?;
            let copied = if policy == CopyPolicy::Copy {
                Some(
                    phases
                        .operation(effect::EFFECT_COPY, || io::copy(&mut source, &mut output))
                        .map_err(|e| Failure::io(operation, from, e))?,
                )
            } else {
                #[cfg(target_os = "linux")]
                {
                    match phases.operation(effect::EFFECT_CLONE, || {
                        rustix::fs::ioctl_ficlone(&output, &source).map_err(io::Error::from)
                    }) {
                        Ok(()) => None,
                        Err(e)
                            if policy == CopyPolicy::ReflinkOrCopy
                                && !matches!(
                                    e.kind(),
                                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied | io::ErrorKind::AlreadyExists
                                ) =>
                        {
                            phases
                                .operation(effect::EFFECT_TRUNCATE, || output.set_len(0))
                                .map_err(|e| Failure::io(operation, to, e))?;
                            Some(
                                phases
                                    .operation(effect::EFFECT_COPY, || io::copy(&mut source, &mut output))
                                    .map_err(|e| Failure::io(operation, from, e))?,
                            )
                        }
                        Err(e) => return Err(Failure::io(operation, to, e)),
                    }
                }
                #[cfg(not(target_os = "linux"))]
                unreachable!()
            };
            preserve_file(&output, metadata, to, postcheck, phases)?;
            (copied, Some(source), output)
        }
        policy => {
            let copied = phases
                .operation(effect::EFFECT_CLONE_OR_COPY_BACKEND, || match policy {
                    CopyPolicy::ReflinkRequired => reflink_copy::reflink(from, staged).map(|()| None),
                    CopyPolicy::ReflinkOrCopy => reflink_copy::reflink_or_copy(from, staged),
                    CopyPolicy::Copy => unreachable!(),
                })
                .map_err(|e| Failure::io("prepare reflink", to, e))?;
            phases
                .operation(effect::EFFECT_SET_PERMISSIONS, || {
                    fs::set_permissions(staged, platform::writable(metadata.permissions(), false))
                })
                .map_err(|e| Failure::io("open prepared file permissions", to, e))?;
            let output = phases
                .operation(effect::EFFECT_OPEN_OUTPUT, || OpenOptions::new().read(true).write(true).open(staged))
                .map_err(|e| Failure::io("open prepared file", to, e))?;
            preserve_file(&output, metadata, to, postcheck, phases)?;
            (copied, None, output)
        }
    };
    let progress = match copied {
        Some(bytes) => Progress {
            files_copied: 1,
            bytes_copied: bytes,
            ..Progress::default()
        },
        None => Progress {
            files_reflinked: 1,
            bytes_reflinked: metadata.len(),
            ..Progress::default()
        },
    };
    Ok(PreparedLeaf {
        progress,
        _source: source,
        _output: Some(output),
    })
}
