//! Network lifecycle: bringing the Compose stack up and down, building the
//! artifacts it depends on, and tearing generated state back down.
//!
//! Every external process launched here is resolved through
//! [`crate::settings::resolve_executable`] so Windows `.bat`/`.cmd` shims work
//! without a POSIX shell.

use crate::constants;
use crate::docker;
use crate::generate;
use crate::settings::{executable_exists, resolve_executable, Settings};
use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::Command;

/// Options that apply to a Compose action.
#[derive(Debug, Clone, Copy, Default)]
pub struct UpOptions {
    pub observer: bool,
    pub skip_ui: bool,
}

pub fn compose(
    root: &Path,
    settings: &Settings,
    action: &str,
    observer: bool,
    extra: &[String],
) -> Result<()> {
    let mut cmd = docker::docker_command();
    cmd.current_dir(root).args([
        constants::COMPOSE_COMMAND,
        constants::COMPOSE_FILE_FLAG,
        constants::COMPOSE_FILE,
    ]);
    if observer {
        cmd.args([
            constants::COMPOSE_FILE_FLAG,
            constants::OBSERVER_COMPOSE_FILE,
            constants::COMPOSE_PROFILE_FLAG,
            constants::OBSERVER_PROFILE,
        ]);
    }
    cmd.arg(action);
    if action == constants::COMPOSE_UP {
        cmd.arg(constants::DETACH_FLAG);
        // The collector is built from local sources under a fixed image tag, so
        // Compose would otherwise reuse a stale image whenever that tag already
        // exists. Layer caching keeps this cheap when nothing changed.
        if observer {
            cmd.arg(constants::BUILD_FLAG);
        }
    }
    cmd.args(extra);
    let status = cmd
        .status()
        .with_context(|| format!("run docker compose {action}"))?;
    if !status.success() {
        bail!("docker compose {action} failed");
    }
    let _ = settings;
    Ok(())
}

/// Start the network, first making sure everything it mounts actually exists.
pub fn up(root: &Path, settings: &Settings, options: UpOptions) -> Result<()> {
    validate_existing_network(root, settings)?;
    if !options.skip_ui {
        ensure_visualizer_bundle(root)?;
    }
    if options.observer {
        ensure_observer_plugin(root, settings)?;
    }
    compose(root, settings, constants::COMPOSE_UP, options.observer, &[])
}

pub fn destroy(root: &Path, settings: &Settings) -> Result<()> {
    if root.join(constants::COMPOSE_FILE).exists() {
        let _ = compose(root, settings, constants::COMPOSE_DOWN, true, &[]);
    }
    docker::remove_dir_all(settings, &root.join(constants::NODES_DIR))?;
    docker::remove_dir_all(settings, &generate::grafana_runtime_dir(root))?;
    std::fs::remove_dir_all(root.join(constants::RUNTIME_DIR)).ok();
    for path in generate::generated_files() {
        let path = root.join(path);
        if path.exists() {
            std::fs::remove_file(&path)
                .with_context(|| format!("remove {}", path.display()))?;
        }
    }
    Ok(())
}

// -- Observer plugin ----------------------------------------------------------

/// Build the observer plugin JAR if it is missing, and return its path.
pub fn ensure_observer_plugin(root: &Path, settings: &Settings) -> Result<std::path::PathBuf> {
    if let Some(jar) = docker::find_plugin_jar(root) {
        return Ok(jar);
    }
    build_plugin(root, settings)?;
    docker::find_plugin_jar(root)
        .ok_or_else(|| anyhow::anyhow!("plugin build completed without producing a JAR"))
}

/// Run the plugin's Gradle build, passing the versions from `besu-net.toml` so
/// the JAR is stamped with the same values as everything else.
pub fn build_plugin(root: &Path, settings: &Settings) -> Result<()> {
    let plugin_dir = root.join(constants::PLUGIN_DIR);
    if !plugin_dir.exists() {
        bail!("{} not found", plugin_dir.display());
    }
    let launcher = gradle_launcher(&plugin_dir)?;
    let status = Command::new(&launcher)
        .current_dir(&plugin_dir)
        .args([
            format!("-PbesuVersion={}", settings.versions.besu),
            format!("-PpluginVersion={}", settings.versions.plugin),
        ])
        .args(["clean", "test", "jar"])
        .arg("--console=plain")
        .status()
        .with_context(|| format!("run {launcher}"))?;
    if !status.success() {
        bail!("observer plugin build failed");
    }
    Ok(())
}

/// Prefer the committed Gradle wrapper, which pins the Gradle version and needs
/// only a JDK; fall back to a Gradle installation on `PATH`.
fn gradle_launcher(plugin_dir: &Path) -> Result<String> {
    let wrapper = if cfg!(windows) {
        constants::GRADLE_WRAPPER_WINDOWS
    } else {
        constants::GRADLE_WRAPPER_UNIX
    };
    let wrapper_path = plugin_dir.join(wrapper);
    if wrapper_path.exists() {
        return Ok(wrapper_path
            .to_str()
            .context("gradle wrapper path is not valid UTF-8")?
            .to_owned());
    }
    if executable_exists(constants::GRADLE_BINARY) {
        return Ok(resolve_executable(constants::GRADLE_BINARY));
    }
    bail!(
        "no Gradle wrapper at {} and no `gradle` on PATH; install a JDK and re-run, \
         or see the README prerequisites",
        wrapper_path.display()
    )
}

// -- Visualizer bundle --------------------------------------------------------

/// Build the WASM bundle when it is missing or older than its sources, so the
/// gateway never serves an empty document root.
pub fn ensure_visualizer_bundle(root: &Path) -> Result<()> {
    let visualizer = root.join(constants::VISUALIZER_DIR);
    if !visualizer.exists() {
        return Ok(());
    }
    let bundle = root.join(constants::VISUALIZER_DIST_DIR).join("index.html");
    if bundle.exists() && !is_older_than_sources(&bundle, &visualizer.join("src"))? {
        return Ok(());
    }
    if !executable_exists(constants::TRUNK_BINARY) {
        bail!(
            "visualizer bundle is missing or stale and `trunk` is not installed.\n\
             Install it with `cargo install --locked trunk` and re-run, or pass --skip-ui \
             to start the network without rebuilding the UI."
        );
    }
    println!("Building the visualizer bundle with trunk...");
    let status = Command::new(resolve_executable(constants::TRUNK_BINARY))
        .current_dir(&visualizer)
        .args(["build", "--release"])
        .status()
        .context("run trunk build --release")?;
    if !status.success() {
        bail!("trunk build failed");
    }
    Ok(())
}

/// True when any file under `sources` is newer than `artifact`.
fn is_older_than_sources(artifact: &Path, sources: &Path) -> Result<bool> {
    let Ok(built) = artifact.metadata().and_then(|m| m.modified()) else {
        return Ok(true);
    };
    let mut newest = None;
    let mut stack = vec![sources.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                newest = Some(newest.map_or(modified, |current: std::time::SystemTime| {
                    current.max(modified)
                }));
            }
        }
    }
    Ok(newest.is_some_and(|newest| newest > built))
}

// -- Preflight ----------------------------------------------------------------

/// Report which external tools are available, so setup problems surface before
/// a half-started network does.
pub fn doctor(root: &Path, settings: &Settings) -> Result<()> {
    struct Check {
        name: &'static str,
        program: &'static str,
        args: &'static [&'static str],
        required: bool,
        hint: &'static str,
    }

    let checks = [
        Check {
            name: "Docker",
            program: constants::DOCKER_BINARY,
            args: &["--version"],
            required: true,
            hint: "Install Docker Desktop (Windows/macOS) or Docker Engine (Linux).",
        },
        Check {
            name: "Docker Compose",
            program: constants::DOCKER_BINARY,
            args: &["compose", "version"],
            required: true,
            hint: "Compose v2 ships with Docker Desktop; on Linux install the docker-compose-plugin package.",
        },
        Check {
            name: "Java",
            program: constants::JAVA_BINARY,
            args: &["-version"],
            required: false,
            hint: "Needed only for the observer plugin. Install a JDK 25 build (for example Temurin).",
        },
        Check {
            name: "Cargo",
            program: constants::CARGO_BINARY,
            args: &["--version"],
            required: true,
            hint: "Install the Rust toolchain from https://rustup.rs.",
        },
        Check {
            name: "Trunk",
            program: constants::TRUNK_BINARY,
            args: &["--version"],
            required: false,
            hint: "Needed to rebuild the visualizer: cargo install --locked trunk.",
        },
    ];

    println!("besu-net doctor");
    println!("  project root: {}", root.display());
    println!("  Besu version: {}", settings.versions.besu);
    println!(
        "  settings:     {}",
        if root.join(crate::settings::SETTINGS_FILE).exists() {
            crate::settings::SETTINGS_FILE
        } else {
            "built-in defaults (besu-net.toml not found)"
        }
    );
    println!();

    let mut missing_required = Vec::new();
    for check in &checks {
        match docker::tool_version(check.program, check.args) {
            Some(version) => println!("  [ok]      {:<16} {version}", check.name),
            None if check.required => {
                println!("  [MISSING] {:<16} {}", check.name, check.hint);
                missing_required.push(check.name);
            }
            None => println!("  [absent]  {:<16} {}", check.name, check.hint),
        }
    }

    let wrapper = root
        .join(constants::PLUGIN_DIR)
        .join(if cfg!(windows) {
            constants::GRADLE_WRAPPER_WINDOWS
        } else {
            constants::GRADLE_WRAPPER_UNIX
        });
    if wrapper.exists() {
        println!("  [ok]      {:<16} {}", "Gradle wrapper", wrapper.display());
    } else if executable_exists(constants::GRADLE_BINARY) {
        println!("  [ok]      {:<16} using `gradle` from PATH", "Gradle");
    } else {
        println!(
            "  [absent]  {:<16} needed only for the observer plugin",
            "Gradle"
        );
    }

    println!();
    if missing_required.is_empty() {
        println!("All required tools are present.");
        Ok(())
    } else {
        bail!("missing required tools: {}", missing_required.join(", "))
    }
}

/// Refuse to start when a previously created Docker network disagrees with the
/// generated topology, which would otherwise fail obscurely at container start.
fn validate_existing_network(root: &Path, settings: &Settings) -> Result<()> {
    let metadata = root
        .join(constants::RUNTIME_DIR)
        .join(constants::TOPOLOGY_FILE);
    if !metadata.exists() {
        return Ok(());
    }
    let expected: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&metadata)?)?;
    let output = docker::docker_command()
        .args([
            constants::DOCKER_NETWORK_COMMAND,
            constants::DOCKER_INSPECT_COMMAND,
            &settings.networks.besu,
            constants::DOCKER_FORMAT_FLAG,
            constants::DOCKER_SUBNET_FORMAT,
        ])
        .output();
    let Ok(output) = output else {
        return Ok(());
    };
    if !output.status.success() {
        return Ok(());
    }
    let actual = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if let Some(want) = expected.get("subnet").and_then(|value| value.as_str()) {
        if !actual.is_empty() && actual != want {
            bail!(
                "Docker network {} has subnet {actual}, but the generated topology requires \
                 {want}; run destroy first",
                settings.networks.besu
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradle_launcher_prefers_the_committed_wrapper() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let wrapper = if cfg!(windows) {
            constants::GRADLE_WRAPPER_WINDOWS
        } else {
            constants::GRADLE_WRAPPER_UNIX
        };
        std::fs::write(dir.path().join(wrapper), "")?;
        let launcher = gradle_launcher(dir.path())?;
        assert!(launcher.ends_with(wrapper), "{launcher}");
        Ok(())
    }

    #[test]
    fn missing_visualizer_directory_is_not_an_error() -> Result<()> {
        let dir = tempfile::tempdir()?;
        ensure_visualizer_bundle(dir.path())
    }

    #[test]
    fn a_fresh_bundle_is_not_considered_stale() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let sources = dir.path().join("src");
        std::fs::create_dir_all(&sources)?;
        std::fs::write(sources.join("main.rs"), "fn main() {}")?;
        let bundle = dir.path().join("index.html");
        std::fs::write(&bundle, "<html></html>")?;
        assert!(!is_older_than_sources(&bundle, &sources)?);
        Ok(())
    }

    #[test]
    fn a_missing_bundle_counts_as_stale() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let sources = dir.path().join("src");
        std::fs::create_dir_all(&sources)?;
        assert!(is_older_than_sources(&dir.path().join("absent.html"), &sources)?);
        Ok(())
    }

    #[test]
    fn destroy_on_an_empty_tree_succeeds() -> Result<()> {
        let dir = tempfile::tempdir()?;
        destroy(dir.path(), &Settings::default())
    }

    #[test]
    fn network_validation_is_skipped_without_generated_topology() -> Result<()> {
        let dir = tempfile::tempdir()?;
        validate_existing_network(dir.path(), &Settings::default())
    }
}
