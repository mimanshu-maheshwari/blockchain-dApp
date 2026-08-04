use anyhow::{bail, Result};
use std::path::Path;
use std::process::Command;

pub fn compose(root: &Path, action: &str, observer: bool, extra: &[String]) -> Result<()> {
    if action == "up" {
        validate_existing_network(root)?;
        if observer {
            let plugin = ensure_observer_plugin(root)?;
            rewrite_observer_plugin_reference(root, &plugin)?;
        }
    }
    let mut cmd = Command::new("docker");
    cmd.current_dir(root)
        .args(["compose", "-f", "compose.generated.yaml"]);
    if observer {
        cmd.args([
            "-f",
            "compose.observer.generated.yaml",
            "--profile",
            "observer",
        ]);
    }
    cmd.arg(action);
    if action == "up" {
        cmd.arg("-d");
    }
    cmd.args(extra);
    let status = cmd.status()?;
    if !status.success() {
        bail!("docker compose {action} failed");
    }
    Ok(())
}

pub fn destroy(root: &Path, yes: bool) -> Result<()> {
    if !yes {
        bail!("destroy removes generated state; rerun with --yes");
    }
    if root.join("compose.generated.yaml").exists() {
        let _ = compose(root, "down", true, &[]);
    }
    remove_generated_nodes(root)?;
    remove_root_owned_dir(&root.join(".runtime/grafana"))?;
    std::fs::remove_dir_all(root.join(".runtime/besu-net")).ok();
    for path in [
        "compose.generated.yaml",
        "compose.observer.generated.yaml",
        "Caddyfile.generated",
        "prometheus.generated.yml",
        "config/network-manifest.json",
        "config/besu/static-nodes.json",
        "config/besu/config.generated.toml",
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
    let mount = format!("{}:/data", path.display());
    let status = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--user",
            "0:0",
            "--entrypoint",
            "/bin/bash",
            "-v",
            &mount,
            "hyperledger/besu:26.7.0",
            "-lc",
            "rm -rf /data/* /data/.[!.]* /data/..?*",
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
    let nodes = root.join("config/nodes");
    if !nodes.exists() {
        return Ok(());
    }
    let mount = format!("{}:/data", nodes.display());
    let status = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--user",
            "0:0",
            "--entrypoint",
            "/bin/bash",
            "-v",
            &mount,
            "hyperledger/besu:26.7.0",
            "-lc",
            "rm -rf /data/* /data/.[!.]* /data/..?*",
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
    let status = Command::new("bash")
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
    let path = root.join("compose.observer.generated.yaml");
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
    let metadata = root.join(".runtime/besu-net/topology.json");
    if !metadata.exists() {
        return Ok(());
    }
    let expected: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&metadata)?)?;
    let output = Command::new("docker")
        .args([
            "network",
            "inspect",
            "test-besu-network",
            "--format",
            "{{(index .IPAM.Config 0).Subnet}}",
        ])
        .output();
    if let Ok(output) = output {
        if output.status.success() {
            let actual = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if let Some(want) = expected.get("subnet").and_then(|v| v.as_str()) {
                if !actual.is_empty() && actual != want {
                    bail!("Docker network test-besu-network has subnet {actual}, but generated topology requires {want}; run destroy --yes first");
                }
            }
        }
    }
    Ok(())
}
