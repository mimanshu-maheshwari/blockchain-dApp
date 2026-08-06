use crate::constants;
use anyhow::{bail, Result};
use std::path::Path;
use std::process::Command;

pub fn compose(root: &Path, action: &str, observer: bool, extra: &[String]) -> Result<()> {
    if action == constants::COMPOSE_UP {
        validate_existing_network(root)?;
        if observer {
            let plugin = ensure_observer_plugin(root)?;
            rewrite_observer_plugin_reference(root, &plugin)?;
        }
    }
    // TODO: build with --no-cache flag first
    let mut cmd = Command::new(constants::DOCKER_BINARY);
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
        cmd.arg("-d");
    }
    cmd.args(extra);
    let status = cmd.status()?;
    if !status.success() {
        bail!("docker compose {action} failed");
    }
    Ok(())
}

pub fn destroy(root: &Path) -> Result<()> {
    if root.join(constants::COMPOSE_FILE).exists() {
        let _ = compose(root, constants::COMPOSE_DOWN, true, &[]);
    }
    remove_generated_nodes(root)?;
    remove_root_owned_dir(&root.join(constants::GRAFANA_RUNTIME_DIR))?;
    std::fs::remove_dir_all(root.join(constants::RUNTIME_DIR)).ok();
    for path in [
        constants::COMPOSE_FILE,
        constants::OBSERVER_COMPOSE_FILE,
        constants::CADDYFILE,
        constants::PROMETHEUS_CONFIG,
        constants::MANIFEST_FILE,
        constants::STATIC_NODES_FILE,
        constants::GENERATED_CONFIG_FILE,
    ] {
        let p = root.join(path);
        if p.exists() {
            std::fs::remove_file(p)?;
        }
    }
    Ok(())
}

fn remove_root_owned_dir(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let mount = constants::MOUNT_FORMAT.replace("{}", &path.display().to_string());
    let status = Command::new(constants::DOCKER_BINARY)
        .args([
            constants::DOCKER_RUN,
            constants::DOCKER_REMOVE,
            constants::USER_FLAG,
            constants::ROOT_USER,
            constants::ENTRYPOINT_FLAG,
            constants::BASH_BINARY,
            constants::VOLUME_FLAG,
            &mount,
            constants::BESU_IMAGE,
            constants::SHELL_FLAG,
            constants::CLEANUP_COMMAND,
        ])
        .status()?;
    if !status.success() {
        bail!(
            "failed to remove container-owned runtime data under {}",
            path.display()
        );
    }
    std::fs::remove_dir_all(path)?;
    Ok(())
}

fn remove_generated_nodes(root: &Path) -> Result<()> {
    let nodes = root.join(constants::NODES_DIR);
    if !nodes.exists() {
        return Ok(());
    }
    let mount = constants::MOUNT_FORMAT.replace("{}", &nodes.display().to_string());
    let status = Command::new(constants::DOCKER_BINARY)
        .args([
            constants::DOCKER_RUN,
            constants::DOCKER_REMOVE,
            constants::USER_FLAG,
            constants::ROOT_USER,
            constants::ENTRYPOINT_FLAG,
            constants::BASH_BINARY,
            constants::VOLUME_FLAG,
            &mount,
            constants::BESU_IMAGE,
            constants::SHELL_FLAG,
            constants::CLEANUP_COMMAND,
        ])
        .status()?;
    if !status.success() {
        bail!(
            "failed to remove container-owned node data under {}",
            nodes.display()
        );
    }
    std::fs::remove_dir_all(nodes)?;
    Ok(())
}

fn ensure_observer_plugin(root: &Path) -> Result<String> {
    let libs = root.join("besu-observer-plugin/build/libs");
    let find_jar = || {
        std::fs::read_dir(&libs)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".jar") && !n.ends_with("-plain.jar"))
            .min()
    };
    if let Some(jar) = find_jar() {
        return Ok(jar);
    }
    let script = root.join("besu-observer-plugin/build-plugin.sh");
    if !script.exists() {
        bail!("observer plugin JAR is missing; build-plugin.sh was not found");
    }
    let status = Command::new(constants::BASH_COMMAND)
        .arg(&script)
        .current_dir(root)
        .status()?;
    if !status.success() {
        bail!("observer plugin build failed; no plugin JAR was produced");
    }
    find_jar()
        .ok_or_else(|| anyhow::anyhow!("observer plugin build completed without producing a JAR"))
}

fn rewrite_observer_plugin_reference(root: &Path, plugin: &str) -> Result<()> {
    let path = root.join(constants::OBSERVER_COMPOSE_FILE);
    let content = std::fs::read_to_string(&path)?;
    let prefix = "        source: ./besu-observer-plugin/build/libs/";
    let updated = content
        .lines()
        .map(|line| {
            if line.starts_with(prefix) {
                format!("{prefix}{plugin}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(path, format!("{updated}\n"))?;
    Ok(())
}

fn validate_existing_network(root: &Path) -> Result<()> {
    let metadata = root.join(constants::RUNTIME_DIR.to_owned() + "/" + constants::TOPOLOGY_FILE);
    if !metadata.exists() {
        return Ok(());
    }
    let expected: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&metadata)?)?;
    let output = Command::new(constants::DOCKER_BINARY)
        .args([
            constants::DOCKER_NETWORK_COMMAND,
            constants::DOCKER_INSPECT_COMMAND,
            constants::BESU_NETWORK_NAME,
            constants::DOCKER_FORMAT_FLAG,
            "{{(index .IPAM.Config 0).Subnet}}",
        ])
        .output();
    if let Ok(output) = output {
        if output.status.success() {
            let actual = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if let Some(want) = expected.get("subnet").and_then(|v| v.as_str()) {
                if !actual.is_empty() && actual != want {
                    bail!("Docker network {} has subnet {actual}, but generated topology requires {want}; run destroy first", constants::BESU_NETWORK_NAME);
                }
            }
        }
    }
    Ok(())
}
