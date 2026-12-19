use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

/// kite server: your interests, fed.
///
/// These flags only say how kite runs on this machine. Everything you tune
/// (sources, intervals, scoring) is a setting kept in kite's database.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    #[command(subcommand)]
    cmd: Option<Cmd>,

    /// Fetch through the fetch service (`kite fetch`) on this socket,
    /// rather than in kite itself.
    #[arg(long, env = "KITE_FETCHER", value_name = "PATH")]
    fetcher: Option<PathBuf>,

    /// Address to listen on. Must be loopback, with the login proxy on the
    /// same machine, unless `--allow-non-loopback` is set.
    #[arg(long, env = "KITE_ADDR", default_value = "127.0.0.1:7879")]
    addr: SocketAddr,

    /// Let `KITE_ADDR` be an address other machines can reach, as when the
    /// proxy runs elsewhere. Every request still needs the proxy's secret.
    #[arg(long, env = "KITE_ALLOW_NON_LOOPBACK")]
    allow_non_loopback: bool,

    /// Path to the SQLite database file. Created if missing.
    #[arg(long, env = "KITE_DB", default_value = "kite.db")]
    db: PathBuf,

    /// Local development: skip login and treat every request as this user.
    /// Debug builds only; a release build has no such mode.
    #[cfg(debug_assertions)]
    #[arg(long, env = "KITE_DEV", value_name = "USER")]
    dev: Option<String>,

    /// File holding the secret the proxy sends in `X-Kite-Proxy-Secret`:
    /// one line, or two while you rotate it. Must be `chmod 600`. Make one
    /// with `openssl rand -hex 32`.
    #[arg(long, env = "KITE_PROXY_SECRET_FILE", value_name = "PATH")]
    proxy_secret_file: Option<PathBuf>,

    /// The one user kite serves, exactly as the proxy names them. Anyone
    /// else the proxy lets through is refused.
    #[arg(long, env = "KITE_OWNER", value_name = "USER")]
    owner: Option<String>,

    /// The header the proxy names the signed-in user in.
    #[arg(long, env = "KITE_USER_HEADER", default_value = kite::auth::IdentityHeaders::DEFAULT_USER)]
    user_header: String,

    /// The header the proxy names an agent's token or app in; absent, empty
    /// or `-` means a person. Unset: kite can't tell agents apart.
    #[arg(long, env = "KITE_AGENT_HEADER", value_name = "HEADER")]
    agent_header: Option<String>,

    /// The header the proxy sends `read` or `read-write` in; anything else,
    /// or nothing, is read only. Unset: every caller may write.
    #[arg(long, env = "KITE_SCOPE_HEADER", value_name = "HEADER")]
    scope_header: Option<String>,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Run the fetch service: every page, feed and API kite reads goes
    /// through it, so it can run as its own user, walled off from private
    /// networks. kite reaches it with `--fetcher`.
    Fetch {
        /// The socket to listen on.
        #[arg(long, env = "KITE_FETCH_SOCKET", value_name = "PATH")]
        socket: PathBuf,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    if let Some(Cmd::Fetch { socket }) = &args.cmd {
        return kite::fetch::serve(socket).await;
    }
    check_addr(args.addr, args.allow_non_loopback)?;
    let auth = match dev_mode(&args)? {
        Some(auth) => auth,
        None => {
            let path = args.proxy_secret_file.as_deref().context(
                "set KITE_PROXY_SECRET_FILE: kite refuses to start without the proxy's secret",
            )?;
            let owner = args
                .owner
                .as_deref()
                .context("set KITE_OWNER to the user the proxy names you as")?;
            kite::auth::Auth::Proxy {
                secrets: kite::auth::ProxySecrets::from_file(path)?,
                owner: kite::auth::Owner::new(owner)?,
                headers: kite::auth::IdentityHeaders::new(
                    &args.user_header,
                    args.agent_header.as_deref(),
                    args.scope_header.as_deref(),
                )?,
            }
        }
    };
    let db = kite::db::Db::open(&args.db)?;
    let schema = db.call(|c| Ok(kite::db::schema_version(c)?)).await?;
    tracing::info!(path = %args.db.display(), schema, "database ready");
    let mut state = kite::AppState::new(db);
    if let Some(socket) = &args.fetcher {
        tracing::info!(socket = %socket.display(), "fetching through kite's fetch service");
        state = state.with_fetcher(kite::fetch::Fetcher::service(socket.clone()));
    }
    kite::sources::spawn(state.clone());
    kite::analyzer::spawn(state.clone());
    kite::ideas_job::spawn(state.clone());
    let app = kite::app(state, auth);

    let listener = tokio::net::TcpListener::bind(args.addr)
        .await
        .with_context(|| format!("binding {}", args.addr))?;
    tracing::info!(addr = %args.addr, version = env!("CARGO_PKG_VERSION"), "kite listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

#[cfg(debug_assertions)]
fn dev_mode(args: &Args) -> anyhow::Result<Option<kite::auth::Auth>> {
    Ok(args
        .dev
        .clone()
        .filter(|u| !u.trim().is_empty())
        .map(|user| {
            tracing::warn!(%user, "dev mode: no login, every request is this user");
            kite::auth::Auth::Dev(user)
        }))
}

/// Release builds have no dev mode. Say so rather than quietly ignore
/// KITE_DEV, so nobody thinks a server is open when it isn't, or the other
/// way round.
#[cfg(not(debug_assertions))]
fn dev_mode(_: &Args) -> anyhow::Result<Option<kite::auth::Auth>> {
    anyhow::ensure!(
        std::env::var_os("KITE_DEV").is_none(),
        "KITE_DEV is set, but this is a release build, which always needs login; unset it"
    );
    Ok(None)
}

/// kite trusts its login proxy, so by default only programs on this machine
/// may reach it. Anything wider has to be asked for by name.
fn check_addr(addr: SocketAddr, allow_non_loopback: bool) -> anyhow::Result<()> {
    if addr.ip().is_loopback() {
        return Ok(());
    }
    anyhow::ensure!(
        allow_non_loopback,
        "KITE_ADDR {addr} can be reached from other machines; use a loopback \
         address (127.0.0.1) with the proxy on this machine, or set \
         KITE_ALLOW_NON_LOOPBACK=true if the proxy runs elsewhere"
    );
    tracing::warn!(
        %addr,
        "KITE_ALLOW_NON_LOOPBACK: listening where other machines can reach kite; \
         only the proxy's secret keeps them out, so send it over TLS or a private network"
    );
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
    tracing::info!("shutting down");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_unless_asked() {
        for ok in ["127.0.0.1:7879", "[::1]:7879", "127.0.0.2:1"] {
            assert!(check_addr(ok.parse().unwrap(), false).is_ok(), "{ok}");
        }
        for wide in ["0.0.0.0:7879", "[::]:7879", "192.168.1.5:7879"] {
            assert!(check_addr(wide.parse().unwrap(), false).is_err(), "{wide}");
            assert!(check_addr(wide.parse().unwrap(), true).is_ok(), "{wide}");
        }
    }
}
