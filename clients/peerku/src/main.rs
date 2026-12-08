//! peerku: end-to-end encrypted chat in your terminal.

mod core;
mod net;
mod store;
mod theme;
mod tui;

use std::{io::Write, path::PathBuf, process::ExitCode, time::Duration};

use anyhow::Context;
use clap::{Parser, Subcommand};

use crate::core::{Client, Config, Event, sanitize, user_error};

/// The production gateway (set at build time with `PEERKU_PROD_SERVER`) and the CA that signed its
/// certificate, built in so a plain `peerku` talks to the real server. `--server` and `--ca` point it anywhere else (the local stack).
const PROD_SERVER: &str = match option_env!("PEERKU_PROD_SERVER") {
    Some(s) => s,
    None => "localhost:7443",
};
const PROD_CA: &[u8] = include_bytes!("../ca/production.crt");

#[derive(Parser)]
#[command(
    name = "peerku",
    version,
    about = "End-to-end encrypted chat in your terminal"
)]
struct Cli {
    /// Profile name. Each profile is its own account on this machine.
    #[arg(long, short, default_value = "default", env = "PEERKU_PROFILE")]
    profile: String,
    /// Gateway address.
    #[arg(long, short, default_value = PROD_SERVER, env = "PEERKU_SERVER")]
    server: String,
    /// CA certificate that signed the gateway's certificate. Defaults to the production CA built
    /// into the client.
    #[arg(long, env = "PEERKU_CA")]
    ca: Option<PathBuf>,
    /// Where profiles are stored. Default: ~/.local/share/peerku
    #[arg(long, env = "PEERKU_HOME")]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Open the chat UI (the default).
    Tui,
    /// Create an account and exit.
    Register { username: String },
    /// Show this profile's account.
    Whoami,
    /// Send one message and exit.
    Say { peer: String, text: String },
    /// Print incoming messages for a few seconds and exit.
    Listen {
        #[arg(long, default_value_t = 5)]
        seconds: u64,
    },
    /// Delete your account on the server and this profile's history and keys.
    DeleteAccount {
        /// Skip the prompt; the username must still be given.
        #[arg(long)]
        confirm: Option<String>,
    },
}

fn home(cli: &Cli) -> anyhow::Result<PathBuf> {
    match &cli.home {
        Some(h) => Ok(h.clone()),
        None => Ok(
            PathBuf::from(std::env::var("HOME").context("HOME is not set")?)
                .join(".local/share/peerku"),
        ),
    }
}

/// The CA file to trust: the one given, or the built in production CA written next to the profiles.
fn ca_path(cli: &Cli, home: &std::path::Path) -> anyhow::Result<PathBuf> {
    if let Some(ca) = &cli.ca {
        return Ok(ca.clone());
    }
    std::fs::create_dir_all(home)?;
    let path = home.join("production-ca.crt");
    if std::fs::read(&path).ok().as_deref() != Some(PROD_CA) {
        std::fs::write(&path, PROD_CA)?;
    }
    Ok(path)
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {}", user_error(&e));
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    let home = home(&cli)?;
    let dir = home.join(&cli.profile);
    let ca = ca_path(&cli, &home)?;
    let (client, events) = Client::open(
        &dir,
        Config {
            server: cli.server.clone(),
            ca,
        },
    )?;

    match cli.command.unwrap_or(Command::Tui) {
        Command::Tui => tui::run(client, events).await,
        Command::Whoami => {
            match client.username() {
                Some(name) => println!("{name} (profile {}, {})", cli.profile, dir.display()),
                None => println!(
                    "no account in profile {} yet; run peerku register <username>",
                    cli.profile
                ),
            }
            Ok(())
        }
        Command::Register { username } => {
            let node = client.connect(Some(&username)).await?;
            println!("registered {username}, connected to {node}");
            Ok(())
        }
        Command::Say { peer, text } => {
            let node = client.connect(None).await?;
            let conv = client.open_dm(&peer).await?;
            client.send_text(&conv, &text).await?;
            println!("sent to {peer} through {node}");
            Ok(())
        }
        Command::Listen { seconds } => listen(&client, events, seconds).await,
        Command::DeleteAccount { confirm } => {
            let name = client
                .username()
                .context("there's no account in this profile")?;
            let typed = match confirm {
                Some(c) => c,
                None => {
                    print!(
                        "This deletes @{name} on the server and this profile's history and keys, for good. Type the username to confirm: "
                    );
                    std::io::stdout().flush()?;
                    let mut line = String::new();
                    std::io::stdin().read_line(&mut line)?;
                    line.trim().to_owned()
                }
            };
            if typed != name {
                anyhow::bail!("that doesn't match {name}, nothing was deleted");
            }
            client.connect(None).await?;
            client.delete_account(&typed).await?;
            println!("deleted {name}");
            Ok(())
        }
    }
}

async fn listen(
    client: &Client,
    mut events: tokio::sync::mpsc::UnboundedReceiver<Event>,
    seconds: u64,
) -> anyhow::Result<()> {
    let node = client.connect(None).await?;
    println!(
        "listening on {node} for {seconds}s as {}",
        client.username().unwrap_or_default()
    );
    let deadline = tokio::time::sleep(Duration::from_secs(seconds));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            () = &mut deadline => return Ok(()),
            Some(event) = events.recv() => match event {
                Event::Message { conv_id, msg_id } => {
                    if let Some(m) = client.history(&conv_id).iter().find(|m| m.id == msg_id && !m.from_me) {
                        if m.system {
                            eprintln!("warning: {}", sanitize(&m.text));
                        } else {
                            println!("{}: {}", sanitize(&m.sender), sanitize(&m.text));
                        }
                    }
                }
                Event::Error(e) => eprintln!("error: {e}"),
                _ => {}
            },
        }
    }
}
