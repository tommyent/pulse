//! Pulse's themes as the app sees them: the built-ins, always there, and the Themes folder's files, read again when it
//! changes. Everything touching the folder runs on one thread of its own; the results are published whole.

use super::folder::{self, Cache, ImportItem, Scan};
use super::{Theme, built_ins};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How long the folder must be quiet before it's read again: an editor's save is several changes.
const SETTLE: Duration = Duration::from_millis(300);

/// The themes at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Themes {
    /// The built-ins, then the folder's in order of name.
    pub all: Vec<Theme>,
    /// A refused file's id, and why.
    pub problems: BTreeMap<String, String>,
    /// About the folder as a whole (too many files).
    pub notice: Option<String>,
}

type Recycle = Box<dyn Fn(&Path) -> Result<(), String> + Send>;
type Notify = Box<dyn Fn() + Send>;

enum Job {
    Changed,
    Import(Vec<PathBuf>, Box<dyn FnOnce(Vec<ImportItem>) + Send>),
    Remove(String, Box<dyn FnOnce(Result<(), String>) + Send>),
}

/// Dropping it ends its thread.
pub struct ThemeStore {
    folder: PathBuf,
    now: Arc<Mutex<Arc<Themes>>>,
    jobs: Sender<Job>,
}

impl ThemeStore {
    /// Writes the examples and the guide and reads the folder, in the background. `recycle` moves a file to the Recycle
    /// Bin; `changed` is called from the store's thread after the published themes change.
    pub fn open(folder: PathBuf, recycle: Recycle, changed: Notify) -> ThemeStore {
        let published = Themes { all: built_ins().to_vec(), problems: BTreeMap::new(), notice: None };
        let now = Arc::new(Mutex::new(Arc::new(published)));
        let (jobs, inbox) = channel();
        let worker = Worker { folder: folder.clone(), cache: Cache::default(), now: now.clone(), recycle, changed };
        std::thread::Builder::new()
            .name("themes".into())
            .spawn(move || worker.run(&inbox))
            .expect("a thread for the Themes folder");
        ThemeStore { folder, now, jobs }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn themes(&self) -> Arc<Themes> {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Something in the folder changed: it's read again once things settle.
    pub fn folder_changed(&self) {
        let _ = self.jobs.send(Job::Changed);
    }

    /// Imports files in one pass; `done` gets each one's outcome on the store's thread, after the new list is published.
    pub fn import(&self, files: Vec<PathBuf>, done: impl FnOnce(Vec<ImportItem>) + Send + 'static) {
        let _ = self.jobs.send(Job::Import(files, Box::new(done)));
    }

    /// Moves an imported theme to the Recycle Bin; `done` as for `import`.
    pub fn remove(&self, id: &str, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let _ = self.jobs.send(Job::Remove(id.to_owned(), Box::new(done)));
    }
}

struct Worker {
    folder: PathBuf,
    cache: Cache,
    now: Arc<Mutex<Arc<Themes>>>,
    recycle: Recycle,
    changed: Notify,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Job>) {
        folder::write_examples(&self.folder, &mut self.cache, SystemTime::now());
        self.scan();
        let mut due: Option<Instant> = None;
        loop {
            let job = match due {
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
            };
            match job {
                Ok(Job::Changed) => due = Some(Instant::now() + SETTLE),
                Ok(Job::Import(files, done)) => {
                    let items = files.iter().map(|f| folder::import_theme(f, &self.folder)).collect();
                    let scan = self.scan();
                    done(folder::reconcile(items, &scan));
                }
                Ok(Job::Remove(id, done)) => {
                    let result = folder::remove_theme(&id, &self.folder, &self.recycle);
                    self.scan();
                    done(result);
                }
                Err(RecvTimeoutError::Timeout) => {
                    due = None;
                    self.scan();
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn scan(&mut self) -> Scan {
        let scan = folder::scan(&self.folder, &mut self.cache);
        let mut all = built_ins().to_vec();
        all.extend(scan.found.iter().cloned());
        let next = Themes { all, problems: scan.issues.clone(), notice: scan.notice.clone() };
        let changed = {
            let mut now = self.now.lock().unwrap_or_else(|e| e.into_inner());
            let changed = **now != next;
            if changed {
                *now = Arc::new(next);
            }
            changed
        };
        if changed {
            (self.changed)();
        }
        scan
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;
    use crate::themes::folder::Outcome;
    use crate::themes::guide;

    #[test]
    fn changes_imports_and_removals_are_published() {
        let dir = TempDir::new("theme-store");
        let folder = dir.0.join("Themes");
        let (sender, changes) = channel();
        let store = ThemeStore::open(
            folder.clone(),
            Box::new(|p| std::fs::remove_file(p).map_err(|e| e.to_string())),
            Box::new(move || {
                let _ = sender.send(());
            }),
        );
        assert_eq!(store.themes().all.len(), 16, "the built-ins at once");
        let wait = Duration::from_secs(20);
        let ids = || store.themes().all.iter().skip(16).map(|t| t.id.clone()).collect::<Vec<_>>();

        let source = dir.0.join("Ember.json");
        std::fs::write(&source, &guide::examples()[0]).unwrap();
        let (done, outcome) = channel();
        store.import(vec![source.clone(), dir.0.join("gone.json")], move |items| done.send(items).unwrap());
        let items = outcome.recv_timeout(wait).unwrap();
        assert!(matches!(&items[0].outcome, Outcome::Added { id, .. } if id == "ember"), "{items:?}");
        assert_eq!(items[1].outcome, Outcome::Failed("- the file isn't there".into()));
        assert_eq!(ids(), ["ember"], "listed before the import reports");
        changes.recv_timeout(wait).unwrap();

        // A file changed from outside is read after the folder is told so.
        std::fs::write(folder.join("two.json"), "{}").unwrap();
        store.folder_changed();
        changes.recv_timeout(wait).unwrap();
        assert!(store.themes().problems.contains_key("two"));

        let (done, removed) = channel();
        store.remove("ember", move |r| done.send(r).unwrap());
        assert_eq!(removed.recv_timeout(wait).unwrap(), Ok(()));
        assert!(ids().is_empty() && !folder.join("ember.json").exists());
    }
}
