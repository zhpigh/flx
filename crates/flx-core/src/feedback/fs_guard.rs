//! Symlink-safe, `0700`-enforced directory & path-confinement guards for feedback persistence.

use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use crate::feedback::schema::FeedbackError;

/// Verify every component of `dir` is free of symlinks (allowing only macOS OS-level root
/// `/var` and `/tmp` prefixes when strictly above the target), create missing directories with
/// `0700`, and enforce `0700` on `dir` when `enforce_leaf_mode` is true.
pub fn ensure_secure_dir_0700(
    dir: &Path,
    enforce_leaf_mode: bool,
) -> Result<PathBuf, FeedbackError> {
    if dir.as_os_str().is_empty() {
        return Err(FeedbackError::InvalidConfig(
            "feedback directory path must not be empty".to_string(),
        ));
    }
    for comp in dir.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(FeedbackError::Io(Error::new(
                ErrorKind::PermissionDenied,
                format!("refusing parent traversal '..' in path: {}", dir.display()),
            )));
        }
    }

    let components: Vec<Component<'_>> = dir.components().collect();
    let mut current = PathBuf::new();
    let total = components.len();
    for (idx, comp) in components.into_iter().enumerate() {
        current.push(comp.as_os_str());
        if matches!(
            comp,
            Component::RootDir | Component::Prefix(_) | Component::CurDir
        ) {
            continue;
        }
        let is_leaf = idx + 1 == total;
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    if !is_leaf && is_macos_system_root_symlink(&current) {
                        continue;
                    }
                    return Err(FeedbackError::Io(Error::new(
                        ErrorKind::PermissionDenied,
                        format!(
                            "refusing to traverse or write through symlink directory: {}",
                            current.display()
                        ),
                    )));
                }
                if !meta.file_type().is_dir() {
                    return Err(FeedbackError::Io(Error::new(
                        ErrorKind::PermissionDenied,
                        format!(
                            "expected directory component, found non-directory: {}",
                            current.display()
                        ),
                    )));
                }
                if is_leaf && enforce_leaf_mode {
                    set_dir_mode_0700(&current)?;
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {
                create_dir_0700(&current)?;
                let created_meta = fs::symlink_metadata(&current)?;
                if created_meta.file_type().is_symlink() || !created_meta.file_type().is_dir() {
                    return Err(FeedbackError::Io(Error::new(
                        ErrorKind::PermissionDenied,
                        format!(
                            "directory replaced by non-directory during creation: {}",
                            current.display()
                        ),
                    )));
                }
                set_dir_mode_0700(&current)?;
            }
            Err(err) => return Err(FeedbackError::Io(err)),
        }
    }

    let final_meta = fs::symlink_metadata(dir)?;
    if final_meta.file_type().is_symlink() || !final_meta.file_type().is_dir() {
        return Err(FeedbackError::Io(Error::new(
            ErrorKind::PermissionDenied,
            format!(
                "refusing non-directory or symlink target: {}",
                dir.display()
            ),
        )));
    }
    Ok(fs::canonicalize(dir)?)
}

/// Ensure `target` is a symlink-free `0700` directory strictly confined within `allowed_root`.
pub fn ensure_confined_dir_0700(
    allowed_root: &Path,
    target: &Path,
) -> Result<PathBuf, FeedbackError> {
    let canon_root = ensure_secure_dir_0700(allowed_root, true)?;
    let canon_target = ensure_secure_dir_0700(target, true)?;
    if !canon_target.starts_with(&canon_root) {
        return Err(FeedbackError::Io(Error::new(
            ErrorKind::PermissionDenied,
            format!(
                "refusing directory outside controlled feedback root: {}",
                target.display()
            ),
        )));
    }
    Ok(canon_target)
}

/// Verify all parent directories of `file_path` are symlink-free (creating missing ones as `0700`
/// when `create_missing` is true) and that `file_path` itself does not use `..`.
pub fn ensure_secure_parent_for_file(
    file_path: &Path,
    create_missing: bool,
) -> Result<(), FeedbackError> {
    for comp in file_path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(FeedbackError::Io(Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "refusing parent traversal '..' in file path: {}",
                    file_path.display()
                ),
            )));
        }
    }
    let Some(parent) = file_path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    if create_missing {
        ensure_secure_dir_0700(parent, true)?;
        return Ok(());
    }
    // Read/dismiss check: walk existing components without creating missing dirs.
    let components: Vec<Component<'_>> = parent.components().collect();
    let total = components.len();
    let mut current = PathBuf::new();
    for (idx, comp) in components.into_iter().enumerate() {
        current.push(comp.as_os_str());
        if matches!(
            comp,
            Component::RootDir | Component::Prefix(_) | Component::CurDir
        ) {
            continue;
        }
        let is_leaf = idx + 1 == total;
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    if !is_leaf && is_macos_system_root_symlink(&current) {
                        continue;
                    }
                    return Err(FeedbackError::Io(Error::new(
                        ErrorKind::PermissionDenied,
                        format!(
                            "refusing to traverse symlink parent directory: {}",
                            current.display()
                        ),
                    )));
                }
                if !meta.file_type().is_dir() {
                    return Err(FeedbackError::Io(Error::new(
                        ErrorKind::PermissionDenied,
                        format!("parent component is not a directory: {}", current.display()),
                    )));
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(FeedbackError::Io(err)),
        }
    }
    Ok(())
}

/// Resolve a user-private feedback state directory without predictable `/tmp` fallbacks.
pub fn resolve_private_feedback_dir(subdir: &str) -> Result<PathBuf, FeedbackError> {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_absolute() {
            return Ok(PathBuf::from(trimmed)
                .join("flx")
                .join("feedback")
                .join(subdir));
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && Path::new(s).is_absolute());
    if let Some(home_dir) = home {
        return Ok(PathBuf::from(home_dir)
            .join(".flx")
            .join("feedback")
            .join(subdir));
    }
    Err(FeedbackError::InvalidConfig(
        "no private HOME or XDG_STATE_HOME directory available; refusing predictable /tmp fallback"
            .to_string(),
    ))
}

fn is_macos_system_root_symlink(path: &Path) -> bool {
    cfg!(target_os = "macos") && (path == Path::new("/var") || path == Path::new("/tmp"))
}

fn create_dir_0700(path: &Path) -> Result<(), FeedbackError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(path).map_err(FeedbackError::Io)
    }
    #[cfg(not(unix))]
    {
        fs::DirBuilder::new()
            .create(path)
            .map_err(FeedbackError::Io)
    }
}

fn set_dir_mode_0700(path: &Path) -> Result<(), FeedbackError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(FeedbackError::Io)?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}
