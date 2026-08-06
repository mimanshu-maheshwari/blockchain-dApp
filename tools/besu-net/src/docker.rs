//! Cross-platform Docker invocation helpers.
//!
//! All Besu operator commands run inside the pinned `hyperledger/besu` image
//! rather than against a host installation, so Besu never has to be installed
//! locally and the exact release used at runtime performs key and genesis
//! generation. Command shapes follow the upstream Besu documentation.
//!
//! Two portability rules apply to every invocation:
//!
//! * Bind mounts use `--mount type=bind,source=...,target=...` rather than
//!   `-v host:container`, because a Windows path such as `D:\Projects\x` makes
//!   the colon-delimited short form ambiguous.
//! * `--user <uid>:<gid>` is passed only on Unix, so files written into the bind
//!   mount are owned by the invoking user instead of root. Docker Desktop on
//!   Windows and macOS already maps ownership correctly.

use crate::constants;
use crate::settings::{resolve_executable, Settings};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A host directory exposed to a container.
pub struct Mount<'a> {
    pub source: &'a Path,
    pub target: &'a str,
    pub read_only: bool,
}

impl Mount<'_> {
    fn to_flag(&self) -> Result<String> {
        let source = self
            .source
            .to_str()
            .with_context(|| format!("path {} is not valid UTF-8", self.source.display()))?;
        let mut flag = format!("type=bind,source={source},target={}", self.target);
        if self.read_only {
            flag.push_str(",readonly");
        }
        Ok(flag)
    }
}

/// Resolve the docker executable for this platform.
pub fn docker_command() -> Command {
    Command::new(resolve_executable(constants::DOCKER_BINARY))
}

/// Run a Besu operator command inside the pinned Besu image.
///
/// `root` is bind-mounted at [`constants::CONTAINER_WORK_DIR`] and becomes the
/// working directory, so `args` should reference paths through
/// [`container_path`].
pub fn besu(settings: &Settings, root: &Path, args: &[String]) -> Result<()> {
    let mount = Mount {
        source: root,
        target: constants::CONTAINER_WORK_DIR,
        read_only: false,
    };
    let mut cmd = docker_command();
    cmd.arg(constants::DOCKER_RUN).arg(constants::DOCKER_REMOVE);
    if let Some(user) = host_user(root) {
        cmd.arg(constants::USER_FLAG).arg(user);
    }
    cmd.arg(constants::MOUNT_FLAG)
        .arg(mount.to_flag()?)
        .arg(constants::WORKDIR_FLAG)
        .arg(constants::CONTAINER_WORK_DIR)
        .arg(constants::ENTRYPOINT_FLAG)
        .arg(constants::BESU_ENTRYPOINT)
        .arg(settings.besu_image())
        .args(args);

    let status = cmd
        .status()
        .with_context(|| format!("run docker (besu {})", args.join(" ")))?;
    if !status.success() {
        bail!("besu {} failed inside {}", args.join(" "), settings.besu_image());
    }
    Ok(())
}

/// Translate a host path under `root` into the path the container sees.
pub fn container_path(root: &Path, path: &Path) -> Result<String> {
    let relative = path.strip_prefix(root).with_context(|| {
        format!(
            "{} must live under the project root {}",
            path.display(),
            root.display()
        )
    })?;
    let mut rendered = String::from(constants::CONTAINER_WORK_DIR);
    for component in relative.components() {
        rendered.push('/');
        rendered.push_str(
            component
                .as_os_str()
                .to_str()
                .context("path component is not valid UTF-8")?,
        );
    }
    Ok(rendered)
}

/// Delete `path`, escalating to a root-owned container only when the host user
/// cannot remove files a container created.
///
/// The in-process removal is always attempted first, so on Windows — and on
/// Unix when `--user` mapping already did its job — no container is spawned.
pub fn remove_dir_all(settings: &Settings, path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    match std::fs::remove_dir_all(path) {
        Ok(()) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {}
        Err(error) => {
            return Err(error).with_context(|| format!("remove {}", path.display()));
        }
    }

    let mount = Mount {
        source: path,
        target: constants::CONTAINER_DATA_DIR,
        read_only: false,
    };
    let status = docker_command()
        .arg(constants::DOCKER_RUN)
        .arg(constants::DOCKER_REMOVE)
        .arg(constants::USER_FLAG)
        .arg(constants::ROOT_USER)
        .arg(constants::ENTRYPOINT_FLAG)
        .arg(constants::CONTAINER_SHELL)
        .arg(constants::MOUNT_FLAG)
        .arg(mount.to_flag()?)
        .arg(settings.besu_image())
        .arg(constants::SHELL_FLAG)
        .arg(constants::CLEANUP_COMMAND)
        .status()
        .with_context(|| format!("run docker to clear {}", path.display()))?;
    if !status.success() {
        bail!(
            "failed to remove container-owned data under {}",
            path.display()
        );
    }
    std::fs::remove_dir_all(path).with_context(|| format!("remove {}", path.display()))?;
    Ok(())
}

/// The `uid:gid` to run containers as, or `None` on platforms where Docker
/// already maps ownership to the invoking user.
#[cfg(unix)]
fn host_user(root: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(root).ok()?;
    Some(format!("{}:{}", metadata.uid(), metadata.gid()))
}

#[cfg(not(unix))]
fn host_user(_root: &Path) -> Option<String> {
    None
}

/// Report the version string of `program`, or `None` when it is not installed.
pub fn tool_version(program: &str, args: &[&str]) -> Option<String> {
    let resolved = resolve_executable(program);
    let output = Command::new(resolved).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let combined = if output.stdout.is_empty() {
        output.stderr
    } else {
        output.stdout
    };
    String::from_utf8_lossy(&combined)
        .lines()
        .next()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
}

/// Locate the observer plugin JAR, ignoring Gradle's `-plain` classifier build.
pub fn find_plugin_jar(root: &Path) -> Option<PathBuf> {
    let libs = root.join(constants::PLUGIN_LIBS_DIR);
    let mut jars = std::fs::read_dir(libs)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "jar")
                && !path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem.ends_with("-plain"))
        })
        .collect::<Vec<_>>();
    jars.sort();
    jars.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_paths_are_posix_under_the_work_dir() {
        let root = Path::new("D:").join("Projects").join("blockchain");
        let nested = root.join("config").join("besu").join("genesis.json");
        assert_eq!(
            container_path(&root, &nested).unwrap(),
            "/work/config/besu/genesis.json"
        );
    }

    #[test]
    fn container_paths_reject_targets_outside_the_root() {
        let root = Path::new("/project");
        assert!(container_path(root, Path::new("/elsewhere/file")).is_err());
    }

    #[test]
    fn mount_flags_use_the_long_form_so_windows_drives_survive() {
        let source = Path::new("D:\\Projects\\blockchain");
        let flag = Mount {
            source,
            target: "/work",
            read_only: false,
        }
        .to_flag()
        .unwrap();
        assert_eq!(flag, "type=bind,source=D:\\Projects\\blockchain,target=/work");
    }

    #[test]
    fn read_only_mounts_are_marked() {
        let flag = Mount {
            source: Path::new("/data"),
            target: "/config",
            read_only: true,
        }
        .to_flag()
        .unwrap();
        assert!(flag.ends_with(",readonly"));
    }

    #[test]
    fn removing_a_missing_path_is_a_no_op() {
        let settings = Settings::default();
        assert!(remove_dir_all(&settings, Path::new("does-not-exist-anywhere")).is_ok());
    }

    #[test]
    fn removing_a_user_owned_tree_does_not_need_docker() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("nested");
        std::fs::create_dir_all(nested.join("deeper")).unwrap();
        std::fs::write(nested.join("deeper").join("file"), "data").unwrap();
        remove_dir_all(&Settings::default(), &nested).unwrap();
        assert!(!nested.exists());
    }
}
