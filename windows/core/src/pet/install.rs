//! The Codex the person installed: its program, its voice helper, and what each may know of this machine.

use super::voice::os_string;
use crate::json::Json;
use crate::providers::{ProviderEnv, antigravity::env_allowed};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

const NO_VOICE: &str = "Install a Codex CLI package with native voice support.";

pub struct Codex {
    program: PathBuf,
    /// The folder that holds `bin` and `codex-resources`.
    package: PathBuf,
}

/// The voice helper of one Codex, and what its manifest says of it.
pub struct VoiceHost {
    program: PathBuf,
    package: PathBuf,
    pub version: String,
    pub commit: String,
}

/// `C:\…` for the `\\?\C:\…` Windows resolves a path to: some programs can't start in the longer form.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// npm's `codex.cmd` starts Node, which starts the program in one of these packages (`bin/codex.js` in
/// `@openai/codex`). Pulse starts it itself: one process instead of three, and the voice helper is beside it.
fn behind_shim(shim: &Path) -> Option<PathBuf> {
    let modules = shim.parent()?.join("node_modules").join("@openai");
    let kinds = [("x64", "x86_64"), ("arm64", "aarch64")];
    let native = usize::from(cfg!(target_arch = "aarch64"));
    [native, 1 - native].into_iter().map(|k| kinds[k]).find_map(|(npm, arch)| {
        let package = format!("codex-win32-{npm}");
        let inside = modules.join("codex").join("node_modules").join("@openai").join(&package);
        [inside, modules.join(&package), modules.join("codex")]
            .into_iter()
            .map(|p| p.join("vendor").join(format!("{arch}-pc-windows-msvc")).join("bin").join("codex.exe"))
            .find(|p| p.is_file())
    })
}

impl Codex {
    pub fn find(env: &ProviderEnv) -> Option<Codex> {
        Codex::at(&env.locate("codex")?)
    }

    fn at(found: &Path) -> Option<Codex> {
        let shim = found.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
        let program = if shim { behind_shim(found) } else { None }.unwrap_or_else(|| found.to_owned());
        // The installer's `current` is a link to the version in use: its package is where it really is.
        let program = plain(program.canonicalize().ok()?);
        let package = program.parent()?.parent()?.to_owned();
        Some(Codex { program, package })
    }

    /// `codex app-server` on its pipes, in the person's own folder.
    pub fn server(&self, home: &Path, vars: impl Iterator<Item = (OsString, OsString)>) -> Command {
        let mut command = Command::new(&self.program);
        command.args(["app-server", "--listen", "stdio://"]).current_dir(home).env_clear();
        command.envs(vars.filter(|(name, _)| server_may_know(&name.to_string_lossy(), cfg!(windows))));
        command
    }

    /// Its voice helper, or why it has none.
    pub fn voice(&self) -> Result<VoiceHost, String> {
        let folder = self.package.join("codex-resources").join("voice");
        let name = if cfg!(windows) { "codex-voice-host.exe" } else { "codex-voice-host" };
        let program = folder.join("bin").join(name);
        let text = |json: &Json, key| json.get(key).as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        // Inside the package itself, never a link out of it.
        let real = program.canonicalize().map(plain).is_ok_and(|real| real == program && real.is_file());
        let manifest = std::fs::read(folder.join("manifest.json")).ok().and_then(|m| Json::parse_bytes(&m).ok());
        let commit = manifest.as_ref().and_then(|m| text(m, "buildCommit"));
        match (real, manifest, commit) {
            (true, Some(manifest), Some(commit)) => Ok(VoiceHost {
                program,
                package: self.package.clone(),
                version: text(&manifest, "appVersion").unwrap_or_default(),
                commit,
            }),
            _ => Err(NO_VOICE.into()),
        }
    }
}

impl VoiceHost {
    pub fn command(&self, vars: impl Iterator<Item = (OsString, OsString)>) -> Command {
        let mut command = Command::new(&self.program);
        command.current_dir(&self.package).env_clear();
        command.envs(vars.filter(|(name, _)| voice_may_know(&name.to_string_lossy())));
        // As Codex starts it: no search for other audio plugins, and no cache of them.
        for name in ["GST_PLUGIN_PATH", "GST_PLUGIN_PATH_1_0", "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0"] {
            command.env(name, "");
        }
        command.env("GST_REGISTRY", if cfg!(windows) { "NUL" } else { "/dev/null" });
        command.env("GST_REGISTRY_UPDATE", "no").env("GST_REGISTRY_FORK", "no");
        command
    }
}

/// The lock that lets one Codex window talk at a time, where Codex keeps it.
pub fn voice_lock(local_app_data: &Path) -> Json {
    os_string(&local_app_data.join("com.openai.codex").join("voice.lock").to_string_lossy())
}

/// What Codex gets of Pulse's environment: what agy gets, its own folder, and the SSH agent, so git works in the
/// commands it runs. Never a token or a key someone keeps in a variable.
fn server_may_know(name: &str, windows: bool) -> bool {
    env_allowed(name, windows)
        || ["CODEX_HOME", "SSH_AUTH_SOCK"]
            .iter()
            .any(|n| if windows { n.eq_ignore_ascii_case(name) } else { *n == name })
}

/// Codex's own list for its helper.
fn voice_may_know(name: &str) -> bool {
    const NAMES: [&str; 17] = [
        "SYSTEMROOT",
        "WINDIR",
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "TEMP",
        "TMP",
        "TMPDIR",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "REQUESTS_CA_BUNDLE",
        "CURL_CA_BUNDLE",
    ];
    NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;
    use std::collections::BTreeMap;

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn env_of(command: &Command) -> BTreeMap<String, String> {
        let text = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
        command.get_envs().filter_map(|(k, v)| Some((text(k), text(v?)))).collect()
    }

    fn vars(names: &[&str]) -> impl Iterator<Item = (OsString, OsString)> {
        names.iter().map(|n| (n.into(), "value".into())).collect::<Vec<_>>().into_iter()
    }

    #[test]
    fn npms_shim_leads_to_the_program_it_starts() {
        let dir = TempDir::new("pet-npm");
        let root = plain(dir.0.canonicalize().unwrap());
        let shim = root.join("codex.cmd");
        put(&shim, "@node");
        assert_eq!(Codex::at(&shim).unwrap().program, shim, "with no package found, the shim itself");
        let vendor = "vendor/x86_64-pc-windows-msvc/bin/codex.exe";
        let mut best = None;
        for package in [
            "node_modules/@openai/codex",
            "node_modules/@openai/codex-win32-x64",
            "node_modules/@openai/codex/node_modules/@openai/codex-win32-x64",
        ] {
            let program = root.join(package).join(vendor);
            put(&program, "");
            let codex = Codex::at(&shim).unwrap();
            assert_eq!(codex.program, program);
            assert_eq!(codex.package, program.parent().unwrap().parent().unwrap());
            best = Some(program);
        }
        assert_eq!(Codex::at(&best.clone().unwrap()).unwrap().program, best.unwrap(), "the program itself too");
        assert!(Codex::at(&root.join("gone.exe")).is_none());
        assert_eq!(plain(r"\\?\C:\a b".into()), PathBuf::from(r"C:\a b"));
        assert_eq!(plain(r"\\?\UNC\host\share".into()), PathBuf::from(r"\\?\UNC\host\share"));
    }

    #[test]
    fn voice_needs_the_helper_and_its_manifest() {
        let dir = TempDir::new("pet-voice");
        let root = plain(dir.0.canonicalize().unwrap());
        put(&root.join("bin/codex"), "");
        let codex = Codex::at(&root.join("bin/codex")).unwrap();
        let why = |codex: &Codex| codex.voice().err();
        assert_eq!(why(&codex).as_deref(), Some(NO_VOICE));
        let voice = root.join("codex-resources/voice");
        let name = if cfg!(windows) { "bin/codex-voice-host.exe" } else { "bin/codex-voice-host" };
        put(&voice.join(name), "");
        for manifest in ["", "{}", r#"{"buildCommit":""}"#, r#"{"buildCommit":7}"#] {
            put(&voice.join("manifest.json"), manifest);
            assert!(why(&codex).is_some(), "{manifest}");
        }
        put(&voice.join("manifest.json"), r#"{"buildCommit":"abc","appVersion":"0.179.0"}"#);
        let host = codex.voice().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((host.commit.as_str(), host.version.as_str()), ("abc", "0.179.0"));
        assert_eq!(host.command(vars(&[])).get_current_dir(), Some(&*root));

        #[cfg(unix)]
        {
            let elsewhere = root.join("elsewhere");
            put(&elsewhere, "");
            std::fs::remove_file(voice.join(name)).unwrap();
            std::os::unix::fs::symlink(&elsewhere, voice.join(name)).unwrap();
            assert!(why(&codex).is_some(), "a link out of the package is not its helper");
        }
    }

    #[test]
    fn neither_program_learns_a_secret() {
        let dir = TempDir::new("pet-env");
        put(&dir.0.join("bin/codex"), "");
        let codex = Codex::at(&dir.0.join("bin/codex")).unwrap();
        let secrets = ["OPENAI_API_KEY", "GITHUB_TOKEN", "AWS_SECRET_ACCESS_KEY", "PULSE_DATA_DIR", "CODEX_API_KEY"];
        let known = ["PATH", "HTTPS_PROXY", "CODEX_HOME", "SSH_AUTH_SOCK"];
        let command = codex.server(&dir.0, vars(&[&secrets[..], &known[..]].concat()));
        assert_eq!(env_of(&command).into_keys().collect::<Vec<_>>(), {
            let mut known = known.to_vec();
            known.sort_unstable();
            known
        });
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["app-server", "--listen", "stdio://"]);
        for name in ["Path", "codex_home", "LocalAppData", "SystemRoot", "ComSpec"] {
            assert!(server_may_know(name, true), "{name}");
        }
        assert!(secrets.iter().all(|s| !server_may_know(s, true) && !voice_may_know(s)));

        let host = VoiceHost { program: "x".into(), package: "y".into(), version: "".into(), commit: "".into() };
        let env =
            env_of(&host.command(vars(&["SystemRoot", "PATH", "CODEX_HOME", "GST_PLUGIN_PATH", "OPENAI_API_KEY"])));
        assert_eq!((env.len(), env["SystemRoot"].as_str(), env["GST_PLUGIN_PATH"].as_str()), (8, "value", ""));
        assert_eq!(env["GST_REGISTRY_UPDATE"], "no");
    }

    #[test]
    fn the_lock_is_where_codex_keeps_it() {
        let units = voice_lock(Path::new("L")).get("Windows").items().iter().flat_map(Json::as_f64).count();
        assert_eq!(units, "L/com.openai.codex/voice.lock".len());
    }
}
