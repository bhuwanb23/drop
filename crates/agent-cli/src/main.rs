use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use agent_core::config;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("agent: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cwd = std::env::current_dir()?;
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.first().map(String::as_str) == Some("config")
        && args.get(1).map(String::as_str) == Some("init")
    {
        return run_config_init(&cwd);
    }

    let root = config::find_project_root(&cwd).ok_or(
        "No git repository found. Run `git init` to initialize one, or navigate to an existing repository.",
    )?;

    let loaded = config::load_project(&root, cfg!(feature = "browser"), config::axe_in_path())?;
    for w in &loaded.warnings {
        eprintln!("warning: {w}");
    }
    println!(
        "agent: config loaded (source: {})",
        loaded
            .config_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "defaults".into())
    );

    let (_conn, path) = agent_core::db::open_project(&root)?;
    println!("agent: database ready at {}", path.display());
    Ok(())
}

fn run_config_init(cwd: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let root = config::find_project_root(cwd).ok_or(
        "No git repository found. Run `git init` to initialize one, or navigate to an existing repository.",
    )?;
    let path = root.join(config::DEFAULT_CONFIG_REL_PATH);
    let mut overwrite = false;
    if path.exists() {
        print!("Config file already exists. Overwrite? (y/N) ");
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        overwrite = matches!(answer.trim().to_lowercase().as_str(), "y" | "yes");
        if !overwrite {
            println!("agent: cancelled; existing config kept");
            return Ok(());
        }
    }

    let (path, models, ecosystems) = config::init_config_file(&root, overwrite)?;
    println!("agent: wrote {}", path.display());
    if models.is_empty() {
        println!("agent: Ollama not reachable; model tiers will auto-detect at startup");
    } else {
        println!("agent: detected Ollama models: {}", models.join(", "));
    }
    if !ecosystems.is_empty() {
        println!("agent: detected ecosystems: {}", ecosystems.join(", "));
    }
    Ok(())
}
