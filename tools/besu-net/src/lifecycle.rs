use anyhow::{bail, Result};
use std::path::Path;
use std::process::Command;

pub fn compose(root: &Path, action: &str, observer: bool, extra: &[String]) -> Result<()> {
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
    let _ = compose(root, "down", true, &[]);
    let _ = std::fs::remove_dir_all(root.join(".runtime/besu-net"));
    let _ = std::fs::remove_dir_all(root.join("config/nodes"));
    for path in [
        "compose.generated.yaml",
        "compose.observer.generated.yaml",
        "Caddyfile.generated",
        "prometheus.generated.yml",
        "config/network-manifest.json",
        "config/besu/static-nodes.json",
    ] {
        let p = root.join(path);
        if p.exists() {
            std::fs::remove_file(p)?;
        }
    }
    Ok(())
}
