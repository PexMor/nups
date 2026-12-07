//! Configuration: CLI flag > environment > ~/.config/nups/config.toml > default.
//! The access token is read from config.toml (`token`) or token.txt next to it,
//! and generated into token.txt (0600) when neither exists.
use anyhow::{Context, Result, bail};
use clap::Parser;
use serde::Deserialize;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

#[derive(Parser, Debug, Default)]
#[command(about = "Web monitor for a NUT-managed UPS")]
pub struct Cli {
    /// Config file (default: ~/.config/nups/config.toml)
    #[arg(long, env = "NUPS_CONFIG")]
    pub config: Option<PathBuf>,
    /// Address to listen on
    #[arg(long, env = "NUPS_LISTEN")]
    pub listen: Option<String>,
    /// NUT upsd address
    #[arg(long, env = "NUT_ADDR")]
    pub nut_addr: Option<String>,
    /// UPS name in NUT
    #[arg(long, env = "NUT_UPS")]
    pub ups: Option<String>,
    #[arg(long, env = "NUT_USER")]
    pub nut_user: Option<String>,
    #[arg(long, env = "NUT_PASSWORD", hide_env_values = true)]
    pub nut_password: Option<String>,
    /// Bearer token for test endpoints (default: config.toml, then token.txt, else generated)
    #[arg(long, env = "NUPS_TOKEN", hide_env_values = true)]
    pub token: Option<String>,
    /// Use the built-in simulated UPS instead of NUT
    #[arg(long, env = "NUPS_MOCK")]
    pub mock: bool,
    #[arg(long, env = "NUPS_DB")]
    pub db: Option<String>,
    #[arg(long, env = "NUPS_STATIC")]
    pub static_dir: Option<String>,
    /// Minimum battery charge (%) to start a test
    #[arg(long)]
    pub min_charge: Option<f64>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(deny_unknown_fields)]
pub struct FileCfg {
    pub listen: Option<String>,
    pub nut_addr: Option<String>,
    pub ups: Option<String>,
    pub nut_user: Option<String>,
    pub nut_password: Option<String>,
    pub token: Option<String>,
    pub mock: Option<bool>,
    pub db: Option<String>,
    pub static_dir: Option<String>,
    pub min_charge: Option<f64>,
}

#[derive(Debug)]
pub struct Cfg {
    pub listen: String,
    pub nut_addr: String,
    pub ups: String,
    pub nut_user: Option<String>,
    pub nut_password: Option<String>,
    pub token: String,
    pub token_source: String,
    pub mock: bool,
    pub db: String,
    pub static_dir: String,
    pub min_charge: f64,
    pub config_path: PathBuf,
    pub config_found: bool,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_dir() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(x) => PathBuf::from(x).join("nups"),
        None => home().join(".config/nups"),
    }
}

pub fn data_dir() -> PathBuf {
    match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        Some(x) => PathBuf::from(x).join("nups"),
        None => home().join(".local/share/nups"),
    }
}

fn expand(p: &str) -> String {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest).to_string_lossy().into_owned(),
        None => p.to_string(),
    }
}

/// Make a secret-bearing file private; returns true if it had to be tightened.
fn ensure_private(path: &Path) -> Result<bool> {
    let mode = std::fs::metadata(path)?.permissions().mode() & 0o777;
    if mode & 0o077 != 0 {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        return Ok(true);
    }
    Ok(false)
}

fn generate_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Token precedence: explicit (CLI/env) > config.toml > token.txt > generate token.txt.
pub fn resolve_token(explicit: Option<String>, file: Option<String>, token_file: &Path) -> Result<(String, String)> {
    let nonempty = |s: Option<String>| s.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    if let Some(t) = nonempty(explicit) {
        return Ok((t, "flag/environment".into()));
    }
    if let Some(t) = nonempty(file) {
        return Ok((t, "config.toml".into()));
    }
    if token_file.exists() {
        if ensure_private(token_file)? {
            tracing::warn!("{} was readable by others; set to 0600", token_file.display());
        }
        let t = std::fs::read_to_string(token_file)
            .with_context(|| format!("reading {}", token_file.display()))?;
        if let Some(t) = nonempty(Some(t)) {
            return Ok((t, token_file.display().to_string()));
        }
    }
    if let Some(dir) = token_file.parent() {
        std::fs::create_dir_all(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).ok();
    }
    let t = generate_token();
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(token_file)
        .with_context(|| format!("creating {}", token_file.display()))?;
    std::io::Write::write_all(&mut f, format!("{t}\n").as_bytes())?;
    ensure_private(token_file)?; // in case it pre-existed empty with looser mode
    Ok((t, format!("generated into {}", token_file.display())))
}

pub fn resolve(cli: Cli, file: FileCfg, config_path: PathBuf, config_found: bool) -> Result<Cfg> {
    let dir = config_path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let (token, token_source) = resolve_token(cli.token, file.token, &dir.join("token.txt"))?;

    let db = match cli.db.or(file.db) {
        Some(d) => expand(&d),
        None => {
            let d = data_dir();
            std::fs::create_dir_all(&d).ok();
            d.join("nups.db").to_string_lossy().into_owned()
        }
    };
    let static_dir = match cli.static_dir.or(file.static_dir) {
        Some(s) => expand(&s),
        None => {
            let installed = data_dir().join("web");
            if installed.join("index.html").exists() {
                installed.to_string_lossy().into_owned()
            } else {
                "../web/dist".into()
            }
        }
    };
    let nut_user = cli.nut_user.or(file.nut_user).filter(|s| !s.is_empty());
    let nut_password = cli.nut_password.or(file.nut_password).filter(|s| !s.is_empty());
    if nut_user.is_some() != nut_password.is_some() {
        bail!("nut_user and nut_password must be set together");
    }
    Ok(Cfg {
        listen: cli.listen.or(file.listen).unwrap_or_else(|| "127.0.0.1:8421".into()),
        nut_addr: cli.nut_addr.or(file.nut_addr).unwrap_or_else(|| "127.0.0.1:3493".into()),
        ups: cli.ups.or(file.ups).unwrap_or_else(|| "ups".into()),
        nut_user,
        nut_password,
        token,
        token_source,
        mock: cli.mock || file.mock.unwrap_or(false),
        db,
        static_dir,
        min_charge: cli.min_charge.or(file.min_charge).unwrap_or(80.0),
        config_path,
        config_found,
    })
}

pub fn load() -> Result<Cfg> {
    let cli = Cli::parse();
    let path = cli.config.clone().unwrap_or_else(|| config_dir().join("config.toml"));
    let (file, found) = if path.exists() {
        if ensure_private(&path)? {
            eprintln!("warning: {} was readable by others (it can hold the NUT password); set to 0600", path.display());
        }
        let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        (toml::from_str::<FileCfg>(&text).with_context(|| format!("parsing {}", path.display()))?, true)
    } else {
        (FileCfg::default(), false)
    };
    resolve(cli, file, path, found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("nups-cfg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn generates_token_once_and_reuses_it() {
        let d = tmp();
        let f = d.join("token.txt");
        let (t1, s1) = resolve_token(None, None, &f).unwrap();
        assert_eq!(t1.len(), 64);
        assert!(s1.starts_with("generated"));
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        let (t2, _) = resolve_token(None, None, &f).unwrap();
        assert_eq!(t1, t2);
    }

    #[test]
    fn loose_token_file_is_tightened() {
        let d = tmp();
        let f = d.join("token.txt");
        std::fs::write(&f, "abc\n").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        let (t, _) = resolve_token(None, None, &f).unwrap();
        assert_eq!(t, "abc");
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn precedence_flag_over_config_over_file() {
        let d = tmp();
        let f = d.join("token.txt");
        std::fs::write(&f, "fromfile\n").unwrap();
        assert_eq!(resolve_token(Some("flag".into()), Some("conf".into()), &f).unwrap().0, "flag");
        assert_eq!(resolve_token(None, Some("conf".into()), &f).unwrap().0, "conf");
        assert_eq!(resolve_token(None, Some("  ".into()), &f).unwrap().0, "fromfile");
    }

    #[test]
    fn file_values_and_cli_override() {
        let d = tmp();
        let file: FileCfg = toml::from_str("ups = \"u1\"\nnut_user = \"x\"\nnut_password = \"y\"\nlisten = \"0.0.0.0:1\"\ndb = \"~/a.db\"").unwrap();
        let cli = Cli { listen: Some("127.0.0.1:2".into()), ..Default::default() };
        let c = resolve(cli, file, d.join("config.toml"), true).unwrap();
        assert_eq!(c.ups, "u1");
        assert_eq!(c.listen, "127.0.0.1:2");
        assert!(c.db.ends_with("/a.db") && !c.db.starts_with('~'));
        assert_eq!(c.nut_user.as_deref(), Some("x"));
        assert!(d.join("token.txt").exists());
    }

    #[test]
    fn rejects_unknown_keys_and_half_credentials() {
        assert!(toml::from_str::<FileCfg>("bogus = 1").is_err());
        let d = tmp();
        let file: FileCfg = toml::from_str("nut_user = \"x\"").unwrap();
        assert!(resolve(Cli::default(), file, d.join("config.toml"), true).is_err());
    }
}
