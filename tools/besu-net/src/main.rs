mod compose;
mod config;
mod constants;
mod docker;
mod generate;
mod lifecycle;
mod settings;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use config::NetworkConfig;
use lifecycle::UpOptions;
use settings::Settings;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "besu-net",
    about = "Generate and operate a dynamic local Besu network",
    long_about = "Generate and operate a dynamic local Besu network.\n\n\
                  Versions, images, ports and topology defaults are declared in besu-net.toml at \
                  the project root. Values resolve as: built-in defaults, then besu-net.toml, then \
                  BESU_NET_* environment variables, then the flags below."
)]
struct Cli {
    /// Project root containing besu-net.toml.
    #[arg(long, global = true, default_value = ".", value_name = "DIR")]
    root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Generate keys, genesis and all deployment files.
    Init(NetworkArgs),
    /// Re-render deployment files without regenerating keys.
    Render(NetworkArgs),
    /// Validate generated state and cross-check declared versions.
    Check,
    /// Report which external tools are installed.
    Doctor,
    /// Start the network.
    Up(UpArgs),
    /// Stop the network, preserving chain data.
    Down(ComposeArgs),
    /// Stop the network and delete all generated state.
    Destroy,
    /// Destroy and regenerate in one step.
    Reset(NetworkArgs),
    /// Show container status.
    Status(ComposeArgs),
    /// Show container logs.
    Logs(LogsArgs),
    /// Print the generated network manifest.
    Manifest,
    /// List each node's gateway paths.
    Ports,
    /// Build the Besu observer plugin JAR.
    Plugin(PluginArgs),
}

/// Topology overrides. Every value is optional: unspecified flags fall through
/// to `besu-net.toml`, so the file stays the single place defaults live.
#[derive(Args, Debug, Clone)]
struct NetworkArgs {
    #[arg(long)]
    validators: Option<u16>,
    #[arg(long)]
    rpc_nodes: Option<u16>,
    #[arg(long)]
    chain_id: Option<u64>,
    #[arg(long)]
    p2p_port: Option<u16>,
    #[arg(long)]
    subnet: Option<String>,
    /// Overwrite existing generated state.
    #[arg(long)]
    force: bool,
}

#[derive(Args, Debug, Clone)]
struct ComposeArgs {
    /// Include the observer plugin and collector.
    #[arg(long)]
    observer: bool,
}

#[derive(Args, Debug, Clone)]
struct UpArgs {
    #[arg(long)]
    observer: bool,
    /// Start without rebuilding the visualizer bundle.
    #[arg(long)]
    skip_ui: bool,
}

#[derive(Args, Debug, Clone)]
struct LogsArgs {
    #[arg(long)]
    service: Option<String>,
    #[arg(long)]
    follow: bool,
}

#[derive(Args, Debug, Clone)]
struct PluginArgs {
    #[command(subcommand)]
    command: PluginCommand,
}

#[derive(Subcommand, Debug, Clone)]
enum PluginCommand {
    /// Compile, test and package the observer plugin.
    Build,
}

/// Absolute project root, without the `\\?\` extended-length prefix that
/// `canonicalize` adds on Windows. Docker rejects that prefix in `--mount`
/// sources, and it makes every printed path unreadable.
fn project_root(requested: PathBuf) -> PathBuf {
    let Ok(canonical) = std::fs::canonicalize(&requested) else {
        return requested;
    };
    let rendered = canonical.to_string_lossy();
    match rendered.strip_prefix(r"\\?\") {
        Some(stripped) => PathBuf::from(stripped),
        None => canonical,
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = project_root(cli.root);
    let settings = Settings::load(&root)?;

    match cli.command {
        Command::Init(args) => {
            let cfg = NetworkConfig::from_args(&root, settings, args)?;
            generate::render(&cfg, true)?;
        }
        Command::Render(args) => {
            let cfg = NetworkConfig::from_args(&root, settings, args)?;
            generate::render(&cfg, false)?;
        }
        Command::Reset(args) => {
            lifecycle::destroy(&root, &settings)?;
            let cfg = NetworkConfig::from_args(&root, settings, args)?;
            generate::render(&cfg, true)?;
        }
        Command::Check => generate::check(&root, &settings)?,
        Command::Doctor => lifecycle::doctor(&root, &settings)?,
        Command::Up(args) => lifecycle::up(
            &root,
            &settings,
            UpOptions {
                observer: args.observer,
                skip_ui: args.skip_ui,
            },
        )?,
        Command::Down(args) => lifecycle::compose(
            &root,
            &settings,
            constants::COMPOSE_DOWN,
            args.observer,
            &[],
        )?,
        Command::Status(args) => lifecycle::compose(
            &root,
            &settings,
            constants::COMPOSE_STATUS,
            args.observer,
            &[],
        )?,
        Command::Logs(args) => {
            let mut extra = Vec::new();
            if args.follow {
                extra.push(constants::FOLLOW_FLAG.to_owned());
            }
            if let Some(service) = args.service {
                extra.push(service);
            }
            lifecycle::compose(&root, &settings, constants::COMPOSE_LOGS, false, &extra)?;
        }
        Command::Destroy => lifecycle::destroy(&root, &settings)?,
        Command::Manifest => {
            let path = root.join(constants::MANIFEST_FILE);
            println!("{}", std::fs::read_to_string(path)?);
        }
        Command::Ports => {
            let manifest = generate::read_manifest(&root)?;
            for node in manifest.nodes {
                println!("{}: {} {}", node.id, node.rpc_url, node.ws_url);
            }
        }
        Command::Plugin(args) => match args.command {
            PluginCommand::Build => lifecycle::build_plugin(&root, &settings)?,
        },
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    /// Topology flags must be optional so besu-net.toml supplies the defaults.
    #[test]
    fn topology_flags_default_to_none() {
        let cli = Cli::parse_from(["besu-net", "init"]);
        let Command::Init(args) = cli.command else {
            panic!("expected init");
        };
        assert_eq!(args.validators, None);
        assert_eq!(args.subnet, None);
        assert!(!args.force);
    }

    #[test]
    fn topology_flags_are_captured_when_given() {
        let cli = Cli::parse_from(["besu-net", "init", "--validators", "6", "--force"]);
        let Command::Init(args) = cli.command else {
            panic!("expected init");
        };
        assert_eq!(args.validators, Some(6));
        assert!(args.force);
    }

    /// Docker's `--mount source=` rejects Windows extended-length paths, so the
    /// root must never carry the `\\?\` prefix.
    #[test]
    fn project_root_has_no_extended_length_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let root = project_root(dir.path().to_path_buf());
        assert!(
            !root.to_string_lossy().starts_with(r"\\?\"),
            "{}",
            root.display()
        );
        assert!(root.is_absolute());
    }

    #[test]
    fn project_root_falls_back_when_the_path_is_absent() {
        let requested = PathBuf::from("no-such-directory-anywhere");
        assert_eq!(project_root(requested.clone()), requested);
    }

    #[test]
    fn up_accepts_observer_and_skip_ui() {
        let cli = Cli::parse_from(["besu-net", "up", "--observer", "--skip-ui"]);
        let Command::Up(args) = cli.command else {
            panic!("expected up");
        };
        assert!(args.observer);
        assert!(args.skip_ui);
    }
}
