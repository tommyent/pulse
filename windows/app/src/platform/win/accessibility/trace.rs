use super::Hwnd;
use eframe::egui::accesskit::{Live, NodeId, Role, TreeUpdate};
use std::{
    cell::Cell,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::{OnceLock, mpsc},
    thread,
    time::Instant,
};

struct Trace {
    start: Instant,
    lines: mpsc::Sender<(u128, String)>,
}

static TRACE: OnceLock<Trace> = OnceLock::new();

pub fn start() {
    if std::env::var_os("PULSE_ALERT_TRACE").as_deref() != Some(std::ffi::OsStr::new("1")) {
        return;
    }
    let start = Instant::now();
    let result = (|| -> io::Result<()> {
        let dir = std::env::var_os("PULSE_DATA_DIR")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("PULSE_ALERT_TRACE requires PULSE_DATA_DIR"))?;
        fs::create_dir_all(&dir)?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(dir.join("narrator-alert.trace"))?;
        let (lines, inbox) = mpsc::channel();
        thread::Builder::new().name("Pulse alert trace".into()).spawn(move || {
            for (ms, line) in inbox {
                if let Err(error) = writeln!(file, "{ms} ms {line}") {
                    eprintln!("Pulse alert trace: {error}");
                    break;
                }
            }
        })?;
        let _ = TRACE.set(Trace { start, lines });
        record(|| format!("start pid={}", std::process::id()));
        Ok(())
    })();
    if let Err(error) = result {
        eprintln!("Pulse alert trace: {error}");
    }
}

pub(super) fn enabled() -> bool {
    TRACE.get().is_some()
}

pub(in crate::platform::win) fn record(message: impl FnOnce() -> String) {
    if let Some(trace) = TRACE.get() {
        let _ = trace.lines.send((trace.start.elapsed().as_millis(), message()));
    }
}

pub(super) fn heading(tree: &TreeUpdate) -> Option<(NodeId, Live)> {
    tree.nodes.iter().find_map(|(id, node)| {
        (node.role() == Role::Heading && node.label().is_some_and(|label| label.starts_with("Usage limit alert")))
            .then(|| (*id, node.live().unwrap_or(Live::Off)))
    })
}

pub(super) fn native_event(hwnd: Hwnd, event: &str, notify: impl FnOnce()) {
    record(|| format!("{event}_begin hwnd={hwnd:p}"));
    notify();
    record(|| format!("{event}_returned hwnd={hwnd:p}"));
}

pub fn usage_tree(tree: &TreeUpdate) {
    if !enabled() {
        return;
    }
    thread_local! { static HAD_ALERT: Cell<bool> = const { Cell::new(false) }; }
    let has_alert = crate::accessibility::first_announcement(tree).is_some();
    if !HAD_ALERT.with(|had| had.replace(has_alert)) && has_alert {
        record(|| "usage_assertive_publish source=eframe".into());
    }
}
