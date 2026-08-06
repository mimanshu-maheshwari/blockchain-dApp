mod config;
mod constants;
mod generate;
mod lifecycle;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use config::NetworkConfig;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "besu-net",
    about = "Generate and operate a dynamic local Besu network"
)]
struct Cli {
    #[arg(long, global = true, default_value = ".", value_name = "DIR")]
    root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    Init(NetworkArgs),
    Render(NetworkArgs),
    Check,
    Up(ComposeArgs),
    Down(ComposeArgs),
    Destroy,
    Reset(NetworkArgs),
    Status(ComposeArgs),
    Logs(LogsArgs),
    Manifest,
    Ports,
}

#[derive(Args, Debug, Clone)]
struct NetworkArgs {
    #[arg(long, default_value_t = constants::DEFAULT_VALIDATORS)]
    validators: u16,
    #[arg(long, default_value_t = constants::DEFAULT_RPC_NODES)]
    rpc_nodes: u16,
    #[arg(long, default_value_t = constants::DEFAULT_CHAIN_ID)]
    chain_id: u64,
    #[arg(long, default_value_t = constants::DEFAULT_P2P_PORT)]
    p2p_port: u16,
    #[arg(long, default_value = constants::DEFAULT_SUBNET)]
    subnet: String,
    #[arg(long)]
    force: bool,
}

#[derive(Args, Debug, Clone)]
struct ComposeArgs {
    #[arg(long)]
    observer: bool,
}

#[derive(Args, Debug, Clone)]
struct LogsArgs {
    #[arg(long)]
    service: Option<String>,
    #[arg(long)]
    follow: bool,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = std::fs::canonicalize(&cli.root).unwrap_or(cli.root);
    match cli.command {
        Command::Init(args) => {
            let cfg = NetworkConfig::from_args(&root, args)?;
            generate::render(&cfg, true)?;
            println!(
                "Generated {} validators and {} RPC nodes",
                cfg.validators, cfg.rpc_nodes
            );
        }
        Command::Render(args) => {
            let cfg = NetworkConfig::from_args(&root, args)?;
            generate::render(&cfg, false)?;
        }
        Command::Reset(args) => {
            lifecycle::destroy(&root)?;
            let cfg = NetworkConfig::from_args(&root, args)?;
            generate::render(&cfg, true)?;
        }
        Command::Check => generate::check(&root)?,
        Command::Up(args) => lifecycle::compose(&root, constants::COMPOSE_UP, args.observer, &[])?,
        Command::Down(args) => {
            lifecycle::compose(&root, constants::COMPOSE_DOWN, args.observer, &[])?
        }
        Command::Status(args) => {
            lifecycle::compose(&root, constants::COMPOSE_STATUS, args.observer, &[])?
        }
        Command::Logs(args) => {
            let mut extra = Vec::new();
            if args.follow {
                extra.push(constants::FOLLOW_FLAG.to_owned());
            }
            if let Some(s) = args.service {
                extra.push(s);
            }
            lifecycle::compose(&root, constants::COMPOSE_LOGS, false, &extra)?;
        }
        Command::Destroy => lifecycle::destroy(&root)?,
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
    }
    Ok(())
}
