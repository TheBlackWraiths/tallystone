mod standalone;

use standalone::{build_links, mcp, peer, update, UPDATED};
use std::path::PathBuf;
use std::time::Duration;
use tallystone_server::{Config, VERSION};
#[cfg(windows)]
use tallystone_server::ConfigPatch;

const HELP: &str = "tallystone-server — community sync server for Tallystone

USAGE:
  tallystone-server [options]                 Start the server
  tallystone-server invite [options]          Print a new invite link and exit
  tallystone-server install [options]         Windows: run in the background with a tray icon,
                                              starting when you log in (no admin needed)
  tallystone-server uninstall                 Windows: stop the background copy and remove it
  tallystone-server connect <link or id>      Reach a server's API from anywhere, without port
                                              forwarding: serves it on this computer
  tallystone-server mcp <link or id>          Let an AI app (Claude, Cursor and others) use a
                                              server's boards from anywhere. The AI app runs
                                              this itself; put the key in TALLYSTONE_API_KEY

OPTIONS:
  --data <dir>         Data folder (env TALLYSTONE_DATA, default ./tallystone-data)
  --bind <addr>        Listen address (env TALLYSTONE_BIND, default 0.0.0.0:<port>)
  --port <n>           Port (env PORT, default 7420)
  --name <name>        Community name when creating a new database (env TALLYSTONE_NAME)
  --public-url <url>   Public address used in web links (env TALLYSTONE_PUBLIC_URL)
  --no-peer            Don't offer tallystone:// links (they work without port forwarding)
  --no-ip-lookup       Don't ask api.ipify.org for this network's public IP
  --no-auto-update     Don't install new server versions from GitHub releases

Port, public address, links, updates and backups can also be changed by the
community's owner in the app: Settings → Community → Server.

CONNECT OPTIONS:
  --port <n>           Port on this computer (default 7480)
  --bind <addr>        Address to serve on instead (e.g. 0.0.0.0:7480 for the whole network)

MCP OPTIONS:
  --key <key>          API key (or env TALLYSTONE_API_KEY, which keeps it out of process lists)

INVITE OPTIONS:
  --role <role>        owner | admin | member | viewer (default member)
  --uses <n>           How many people can use it (default 1)
  --hours <n>          Expires after this many hours (default 72, 0 = never)
";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let original_args = args.clone();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("tallystone-server {VERSION}");
        return;
    }
    let command = match args.first().map(String::as_str) {
        Some(c @ ("invite" | "install" | "uninstall" | "tray" | "connect" | "mcp")) => {
            let c = c.to_string();
            args.remove(0);
            c
        }
        _ => String::new(),
    };

    #[cfg(windows)]
    {
        use standalone::windows as win;
        if command == "tray" || (win::is_tray_copy() && command.is_empty()) {
            win::run_tray();
        }
        if command == "uninstall" {
            match win::uninstall() {
                Ok(msg) => println!("{msg}"),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
            return;
        }
    }
    #[cfg(not(windows))]
    if matches!(command.as_str(), "install" | "uninstall" | "tray") {
        eprintln!("`{command}` is only available on Windows. On Linux, run the server as a systemd service; on macOS, use a launchd agent (see docs/community-server.md).");
        std::process::exit(2);
    }

    // `connect` and `mcp` take the server's link or id first.
    let target = if matches!(command.as_str(), "connect" | "mcp") && args.first().is_some_and(|a| !a.starts_with("--")) { Some(args.remove(0)) } else { None };
    let mut opt = |name: &str| -> Option<String> {
        let i = args.iter().position(|a| a == name)?;
        if i + 1 >= args.len() {
            eprintln!("Missing value for {name}");
            std::process::exit(2);
        }
        let v = args.remove(i + 1);
        args.remove(i);
        Some(v)
    };
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());

    let data_arg = opt("--data").or_else(|| env("TALLYSTONE_DATA"));
    let port_arg = opt("--port").or_else(|| env("PORT"));
    let bind_arg = opt("--bind").or_else(|| env("TALLYSTONE_BIND"));
    let name = opt("--name").or_else(|| env("TALLYSTONE_NAME"));
    let public_url = opt("--public-url").or_else(|| env("TALLYSTONE_PUBLIC_URL"));
    let key = opt("--key").or_else(|| env("TALLYSTONE_API_KEY"));
    let role = opt("--role").unwrap_or_else(|| "member".into());
    let uses = opt("--uses").and_then(|v| v.parse().ok()).unwrap_or(1);
    let hours = opt("--hours").and_then(|v| v.parse().ok()).unwrap_or(72);
    let mut flag = |name: &str| match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    };
    let no_peer = flag("--no-peer");
    let no_ip_lookup = flag("--no-ip-lookup");
    let no_auto_update = flag("--no-auto-update");
    flag("--restarted");
    if let Some(extra) = args.first() {
        eprintln!("Unknown argument: {extra}\n\n{HELP}");
        std::process::exit(2);
    }

    if command == "connect" || command == "mcp" {
        let Some(target) = target else {
            eprintln!("Give the server's tallystone:// link or id: tallystone-server {command} <link or id>");
            std::process::exit(2);
        };
        let peer = peer::id_from(&target).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(2)
        });
        if command == "mcp" {
            // Letters, digits and _ only: it goes into a request header.
            let Some(key) = key.filter(|k| k.starts_with("tsk_") && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) else {
                eprintln!("Set TALLYSTONE_API_KEY to an API key (tsk_...). The community's owner makes one in the app, under Settings > Community > Server > API.");
                std::process::exit(2);
            };
            if let Err(e) = mcp::run(peer, &key) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            return;
        }
        let listen: std::net::SocketAddr = match bind_arg {
            Some(b) => b.parse().unwrap_or_else(|_| {
                eprintln!("--bind needs an address like 127.0.0.1:7480");
                std::process::exit(2)
            }),
            None => ([127, 0, 0, 1], port_arg.and_then(|p| p.parse().ok()).unwrap_or(7480)).into(),
        };
        println!("Connecting to {target}…");
        let result = peer::connect(peer, listen, |addr| {
            let host = if addr.ip().is_unspecified() { "127.0.0.1".to_string() } else { addr.ip().to_string() };
            println!("Connected. Use this address for the server API, while this keeps running:");
            println!();
            println!("  http://{host}:{}{}", addr.port(), "/api/ext/v1");
            println!();
            println!("The connection is encrypted end to end. Stop with Ctrl+C.");
        });
        if let Err(e) = result {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }

    // The installed command-line copy works on the background copy's data.
    #[cfg(windows)]
    let default_data = if standalone::windows::is_installed_copy() {
        standalone::windows::data_dir().display().to_string()
    } else {
        "tallystone-data".to_string()
    };
    #[cfg(not(windows))]
    let default_data = "tallystone-data".to_string();
    let data = data_arg.unwrap_or(default_data);

    #[cfg(windows)]
    {
        use standalone::windows as win;
        // Double-clicked from Explorer: offer to install as a background program.
        let double_clicked = command.is_empty() && win::launched_by_double_click();
        if double_clicked && win::is_installed_copy() {
            // Already installed: make sure the background copy is running.
            let _ = std::process::Command::new(win::install_dir().join(win::TRAY_EXE)).arg("tray").spawn();
            return;
        }
        if command == "install" || double_clicked {
            let go = if double_clicked { win::ask_install() } else { Some(true) };
            match go {
                None => return,
                Some(false) => {}
                Some(true) => {
                    let patch = ConfigPatch {
                        port: port_arg.as_deref().and_then(|p| p.parse().ok()),
                        name: name.clone(),
                        public_url: public_url.clone(),
                        peer: no_peer.then_some(false),
                        ip_lookup: no_ip_lookup.then_some(false),
                    };
                    match win::install(patch, Some(PathBuf::from(&data))) {
                        Ok(dir) => {
                            let msg = format!(
                                "Tallystone Server is installed and running in the background.\n\n\
                                 Find its icon in the system tray (you may need to click the ^ arrow) and choose \
                                 \"Copy invite link\" to get your owner invite.\n\nInstalled to {}\nData folder: {}",
                                dir.display(),
                                win::data_dir().display()
                            );
                            if double_clicked {
                                win::info(&msg);
                            } else {
                                println!("{msg}");
                            }
                        }
                        Err(e) => {
                            if double_clicked {
                                win::error(&e);
                            } else {
                                eprintln!("{e}");
                            }
                            std::process::exit(1);
                        }
                    }
                    return;
                }
            }
        }
    }

    // Flags win over the owner's settings (Settings → Community → Server in the app).
    let saved = tallystone_server::config_for(std::path::Path::new(&data));
    let saved_port = saved.as_ref().and_then(|c| c.port);
    let port: u16 = port_arg.and_then(|p| p.parse().ok()).or(saved_port).unwrap_or(7420);
    let bind = bind_arg.unwrap_or_else(|| format!("0.0.0.0:{port}"));
    let public_url = public_url.or(saved.as_ref().and_then(|c| c.public_url.clone()));
    let no_peer = no_peer || saved.as_ref().is_some_and(|c| !c.peer);
    let no_ip_lookup = no_ip_lookup || saved.as_ref().is_some_and(|c| !c.ip_lookup);
    let auto_update = !no_auto_update && saved.as_ref().map(|c| c.auto_update).unwrap_or(true);
    let cfg = Config { data_dir: PathBuf::from(&data), bind: bind.clone(), name, public_url: public_url.clone() };
    let bound_port = bind.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(port);

    if command == "invite" {
        let code = match tallystone_server::create_invite(&cfg, &role, uses, Some(hours)) {
            Ok(code) => code,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let id = if no_peer { None } else { peer::id(&cfg.data_dir) };
        let links = build_links(id.as_deref(), public_url.as_deref(), bound_port, !no_ip_lookup);
        for (label, link) in links.join(&code) {
            println!("{label}:\n  {link}");
        }
        return;
    }

    update::cleanup();
    tallystone_server::set_standalone(no_auto_update);
    let running = match tallystone_server::start(&cfg) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            pause_if_double_clicked();
            std::process::exit(1);
        }
    };
    println!("Tallystone community server v{VERSION}");
    println!("Data folder: {}", std::fs::canonicalize(&data).unwrap_or_else(|_| PathBuf::from(&data)).display().to_string().trim_start_matches(r"\\?\"));
    println!("Listening on {bind}");
    if plain_http_exposed(&bind, public_url.as_deref()) {
        eprintln!();
        eprintln!("WARNING: serving plain HTTP on {bind}, reachable from other computers.");
        eprintln!("  Invite codes, sign-in tokens and API keys sent to this address can be read by");
        eprintln!("  anyone on the network path. Use the tallystone:// peer-to-peer links (encrypted),");
        eprintln!("  or put the server behind HTTPS and set --public-url https://..., or listen on");
        eprintln!("  this computer only with --bind 127.0.0.1:{port}.");
        eprintln!();
    }

    let peer = if no_peer {
        None
    } else {
        match peer::start(&cfg.data_dir, ([127, 0, 0, 1], running.port).into()) {
            Ok(p) => Some(p),
            Err(e) => {
                eprintln!("{e}");
                None
            }
        }
    };
    let _ = tallystone_server::set_peer_id(&cfg.data_dir, peer.as_ref().map(|p| p.id.as_str()));
    let links = build_links(peer.as_ref().map(|p| p.id.as_str()), public_url.as_deref(), running.port, !no_ip_lookup);
    if let Ok(Some(code)) = tallystone_server::init(&cfg) {
        println!();
        println!("No members yet. Use this one-time owner invite in the Tallystone app");
        println!("(Settings → Community → Join a community):");
        for (label, link) in links.join(&code) {
            println!();
            println!("  {label}:");
            println!("  {link}");
        }
        println!();
        println!("More invites: tallystone-server invite --data \"{data}\"   (or from the app, as an admin)");
    }
    if let Some(p) = &peer {
        if p.wait_online(Duration::from_secs(15)) {
            println!("Peer-to-peer: reachable from anywhere.");
        } else {
            println!("Peer-to-peer: couldn't reach the relay network yet; tallystone:// links start working once it does.");
        }
    }
    // Without auto-update, the owner can still check from the app.
    update::spawn(auto_update, |v| {
        println!("Installed version {v}. Restarting…");
        UPDATED.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    // Serve until stopped, or restart when the owner asks or an update is in place.
    standalone::wait_for_restart();
    println!("Restarting…");
    if let Some(p) = peer {
        p.close();
    }
    running.stop();
    standalone::reexec(&original_args);
}

/// Listening beyond this computer over HTTP, with no HTTPS address in front of it.
fn plain_http_exposed(bind: &str, public_url: Option<&str>) -> bool {
    let loopback = bind.parse::<std::net::SocketAddr>().map(|a| a.ip().is_loopback()).unwrap_or(bind.starts_with("localhost:"));
    !loopback && !public_url.is_some_and(|u| u.trim().starts_with("https://"))
}

fn pause_if_double_clicked() {
    #[cfg(windows)]
    if standalone::windows::launched_by_double_click() {
        standalone::windows::error("The server stopped. See the console window for details.");
    }
}
