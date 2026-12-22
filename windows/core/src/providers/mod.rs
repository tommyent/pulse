//! Reading each provider's usage, ported from `Sources/Pulse/Adapters.swift`. Every reader takes its file locations
//! and network through `ProviderEnv`, so tests run on made-up files and replies only.

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod grok;
pub mod web;

use crate::http::HttpClient;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where each provider's sign-in and tools live on this machine.
pub struct ProviderEnv {
    pub http: Arc<dyn HttpClient>,
    /// The sign-ins made with Connect….
    pub web: Arc<dyn web::WebSession>,
    /// Claude Code's folder: `CLAUDE_CONFIG_DIR`, else `~/.claude` (Claude Code's docs: `%USERPROFILE%\.claude` on
    /// Windows). Holds `.credentials.json`.
    pub claude_dir: PathBuf,
    /// Codex's folder: `CODEX_HOME`, else `~/.codex` (Codex's docs). Holds `auth.json` when Codex stores credentials in
    /// a file, its default; with `cli_auth_credentials_store = "keyring"` they're in the OS credential store instead.
    pub codex_dir: PathBuf,
    /// The Grok CLI's sign-in: `$GROK_HOME/auth.json`, else `~/.grok/auth.json` (Grok Build's docs:
    /// `%USERPROFILE%\.grok` on Windows).
    pub grok_auth: PathBuf,
    /// agy's own log folder, whose changes mark the owner's own Antigravity use.
    pub agy_log_dir: PathBuf,
    /// Folders searched for the providers' CLIs, in order.
    pub search_path: Vec<PathBuf>,
}

impl ProviderEnv {
    /// From this machine's environment on Windows; `None` without a home folder.
    #[cfg(windows)]
    pub fn from_system(http: Arc<dyn HttpClient>) -> Option<ProviderEnv> {
        let home = std::env::home_dir()?;
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let mut search_path: Vec<PathBuf> =
            std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        // Where the CLIs install, in case PATH doesn't name them: agy's installer (%LOCALAPPDATA%\agy\bin), Codex's
        // (%LOCALAPPDATA%\Programs\OpenAI\Codex\bin), npm's global folder (codex.cmd), and per-user bin folders.
        if let Some(local) = var("LOCALAPPDATA") {
            search_path.push(local.join("agy").join("bin"));
            search_path.push(local.join("Programs").join("OpenAI").join("Codex").join("bin"));
        }
        if let Some(appdata) = var("APPDATA") {
            search_path.push(appdata.join("npm"));
        }
        search_path.push(home.join(".local").join("bin"));
        search_path.push(home.join(".codex").join("bin"));
        Some(ProviderEnv {
            http,
            web: Arc::new(web::NoWeb),
            claude_dir: var("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")),
            codex_dir: var("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            grok_auth: var("GROK_HOME").unwrap_or_else(|| home.join(".grok")).join("auth.json"),
            agy_log_dir: home.join(".gemini").join("antigravity-cli").join("log"),
            search_path,
        })
    }

    /// The Mac and Linux builds are for development, on machines whose real sign-ins must stay untouched (the Grok
    /// reader rewrites its auth.json when it refreshes): everything comes from the made-up folder in
    /// `PULSE_PROVIDER_HOME`, laid out like a home folder (`.claude`, `.codex`, `.grok`, `.gemini`, and `bin` for fake
    /// CLIs). `None` without it. CLAUDE_CONFIG_DIR, CODEX_HOME, GROK_HOME and PATH are ignored.
    #[cfg(not(windows))]
    pub fn from_system(http: Arc<dyn HttpClient>) -> Option<ProviderEnv> {
        let home = std::env::var_os("PULSE_PROVIDER_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)?;
        Some(ProviderEnv {
            http,
            web: Arc::new(web::NoWeb),
            claude_dir: home.join(".claude"),
            codex_dir: home.join(".codex"),
            grok_auth: home.join(".grok").join("auth.json"),
            agy_log_dir: home.join(".gemini").join("antigravity-cli").join("log"),
            search_path: vec![home.join("bin")],
        })
    }

    /// The first `name` in `search_path` that is a file; on Windows also `name.exe`, `name.cmd` and `name.bat`.
    pub fn locate(&self, name: &str) -> Option<PathBuf> {
        let names: Vec<String> = if cfg!(windows) {
            ["exe", "cmd", "bat"].iter().map(|ext| format!("{name}.{ext}")).collect()
        } else {
            vec![name.to_owned()]
        };
        self.search_path.iter().flat_map(|dir| names.iter().map(move |n| dir.join(n))).find(|p| is_program(p))
    }
}

#[cfg(unix)]
fn is_program(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(p: &Path) -> bool {
    p.is_file()
}

/// `application/x-www-form-urlencoded`, every byte but the unreserved set percent-encoded ("+" must not stay bare: servers
/// read it as a space).
pub(crate) fn form_encode(fields: &[(&str, &str)]) -> String {
    let enc = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    fields.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

#[cfg(test)]
pub(crate) mod testenv {
    use super::*;
    use crate::http::fake::FakeHttp;
    use crate::storage::tests::TempDir;

    /// A ProviderEnv rooted in a temp folder with an empty search path.
    pub fn env(dir: &TempDir, http: Arc<FakeHttp>) -> ProviderEnv {
        ProviderEnv {
            http,
            web: Arc::new(web::tests::FakeWeb { claude: None, grok: None }),
            claude_dir: dir.0.join(".claude"),
            codex_dir: dir.0.join(".codex"),
            grok_auth: dir.0.join(".grok").join("auth.json"),
            agy_log_dir: dir.0.join(".gemini").join("antigravity-cli").join("log"),
            search_path: vec![dir.0.join("bin")],
        }
    }

    pub fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn form_encoding_escapes_plus_and_spaces() {
        assert_eq!(super::form_encode(&[("a b", "x+y/z~")]), "a%20b=x%2By%2Fz~");
    }
}
