use tallystone_server::{Config, VERSION};
use std::path::PathBuf;

const HELP: &str = "tallystone-server — community sync server for Tallystone

USAGE:
  tallystone-server [options]                 Start the server
  tallystone-server invite [options]          Print a new invite link and exit

OPTIONS:
  --data <dir>         Data folder (env TALLYSTONE_DATA, default ./tallystone-data)
  --bind <addr>        Listen address (env TALLYSTONE_BIND, default 0.0.0.0:<port>)
  --port <n>           Port (env PORT, default 7420)
  --name <name>        Community name when creating a new database (env TALLYSTONE_NAME)
  --public-url <url>   Public address used in invite links (env TALLYSTONE_PUBLIC_URL)

INVITE OPTIONS:
  --role <role>        owner | admin | member | viewer (default member)
  --uses <n>           How many people can use it (default 1)
  --hours <n>          Expires after this many hours (default 72, 0 = never)
";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("tallystone-server {VERSION}");
        return;
    }
    let invite_mode = args.first().map(|a| a == "invite").unwrap_or(false);
    if invite_mode {
        args.remove(0);
    }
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

    let data = opt("--data").or_else(|| env("TALLYSTONE_DATA")).unwrap_or_else(|| "tallystone-data".into());
    let port = opt("--port").or_else(|| env("PORT")).unwrap_or_else(|| "7420".into());
    let bind = opt("--bind").or_else(|| env("TALLYSTONE_BIND")).unwrap_or_else(|| format!("0.0.0.0:{port}"));
    let name = opt("--name").or_else(|| env("TALLYSTONE_NAME"));
    let public_url = opt("--public-url").or_else(|| env("TALLYSTONE_PUBLIC_URL"));
    let role = opt("--role").unwrap_or_else(|| "member".into());
    let uses = opt("--uses").and_then(|v| v.parse().ok()).unwrap_or(1);
    let hours = opt("--hours").and_then(|v| v.parse().ok()).unwrap_or(72);
    if let Some(extra) = args.first() {
        eprintln!("Unknown argument: {extra}\n\n{HELP}");
        std::process::exit(2);
    }

    let cfg = Config { data_dir: PathBuf::from(&data), bind: bind.clone(), name, public_url: public_url.clone() };
    let base = public_url
        .clone()
        .unwrap_or_else(|| format!("http://localhost:{}", bind.rsplit(':').next().unwrap_or("7420")));
    let base = base.trim_end_matches('/');

    if invite_mode {
        match tallystone_server::create_invite(&cfg, &role, uses, Some(hours)) {
            Ok(code) => println!("{base}/join/{code}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let running = match tallystone_server::start(&cfg) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    println!("Tallystone community server v{VERSION}");
    println!("Data folder: {}", std::fs::canonicalize(&data).unwrap_or_else(|_| PathBuf::from(&data)).display().to_string().trim_start_matches(r"\\?\"));
    println!("Listening on {bind}");
    if let Ok(Some(code)) = tallystone_server::init(&cfg) {
        println!();
        println!("No members yet. Use this one-time owner invite in the Tallystone app");
        println!("(Settings → Community → Join a community):");
        println!();
        println!("  {base}/join/{code}");
        println!();
        if public_url.is_none() {
            println!("Replace localhost with this machine's address if you connect from another computer,");
            println!("or start with --public-url https://your-domain to print the right link.");
        }
    }
    let _ = running.port;
    // Serve until the process is stopped.
    loop {
        std::thread::park();
    }
}
