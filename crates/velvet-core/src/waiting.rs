//! Edits that wait for a sync, for apps the system can stop at any time.
//!
//! The engine runs one thing at a time and a sync includes the network, so an
//! edit made meanwhile waits in memory. Such an edit is also stored, in a file
//! beside the database, until it has run; the next start runs what is left.
//! The web app does the same (`apps/web/src/engine/waitingEdits.ts`).

use crate::engine::{Command, CommandOutput, Engine};
use crate::error::{Result, VelvetError};
use crate::model::TaskId;
use futures::lock::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;

const FILE: &str = "waiting-edits.json";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Edit {
    command: Command,
    /// The id an `AddTask` gives its task, so that running it twice adds one
    /// task. Every edit has one: it also names the edit.
    id: Uuid,
}

/// Not stored: what changes nothing, imports (a dialog waits for them), and
/// `Undo`. The app can stop between an edit running and its stored copy going,
/// so a stored edit may run twice: a second `Undo` would undo something else.
fn stored(cmd: &Command) -> bool {
    !matches!(
        cmd,
        Command::Undo
            | Command::ExportJson
            | Command::ExportTaskwarrior
            | Command::PreviewTaskwarriorImport { .. }
            | Command::ImportTaskwarrior { .. }
            | Command::ImportGoogle { .. }
            | Command::PreviewImport { .. }
            | Command::ImportTasks { .. }
    )
}

pub struct WaitingEdits {
    path: PathBuf,
    holds: AtomicUsize,
    edits: Mutex<Vec<Edit>>,
}

/// While it lives, edits wait for the engine (see [`WaitingEdits::hold`]).
pub struct Hold<'a>(&'a WaitingEdits);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.0.holds.fetch_sub(1, Ordering::SeqCst);
    }
}

impl WaitingEdits {
    /// Runs what the last session left in `dir`. An edit that no longer fits
    /// (its task is gone) is dropped.
    pub async fn open(dir: &Path, engine: &Engine) -> WaitingEdits {
        let path = dir.join(FILE);
        let mut left: Vec<Edit> = match std::fs::read(&path) {
            Ok(json) => serde_json::from_slice(&json).unwrap_or_else(|e| {
                eprintln!("velvet: couldn't read the waiting edits: {e}");
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        while let Some(edit) = left.first() {
            if let Err(e) = apply(engine, edit.clone()).await {
                eprintln!("velvet: an edit from the last session failed: {}", e.kind());
                // Not the edit's fault: it and the ones after it stay for the
                // next start.
                if matches!(e, VelvetError::Storage(_) | VelvetError::UpdateRequired) {
                    break;
                }
            }
            left.remove(0);
            save(&path, &left);
        }
        WaitingEdits {
            path,
            holds: AtomicUsize::new(0),
            edits: Mutex::new(left),
        }
    }

    /// Marks the engine as held by something slow, such as a sync.
    pub fn hold(&self) -> Hold<'_> {
        self.holds.fetch_add(1, Ordering::SeqCst);
        Hold(self)
    }

    /// [`Engine::exec`], storing the edit first when it would wait.
    pub async fn exec(&self, engine: &Engine, command: Command) -> Result<CommandOutput> {
        let mut edits = self.edits.lock().await;
        if !stored(&command) || (self.holds.load(Ordering::SeqCst) == 0 && edits.is_empty()) {
            // Sent before the lock goes, so edits keep their order.
            let mut run = std::pin::pin!(engine.exec(command));
            let sent = futures::poll!(run.as_mut());
            drop(edits);
            return match sent {
                std::task::Poll::Ready(out) => out,
                std::task::Poll::Pending => run.await,
            };
        }
        let edit = Edit {
            command,
            id: Uuid::new_v4(),
        };
        let id = edit.id;
        edits.push(edit.clone());
        save(&self.path, &edits);
        let mut run = std::pin::pin!(apply(engine, edit));
        let sent = futures::poll!(run.as_mut());
        drop(edits);
        let out = match sent {
            std::task::Poll::Ready(out) => out,
            std::task::Poll::Pending => run.await,
        };
        let mut edits = self.edits.lock().await;
        edits.retain(|e| e.id != id);
        save(&self.path, &edits);
        out
    }
}

async fn apply(engine: &Engine, edit: Edit) -> Result<CommandOutput> {
    match edit.command {
        Command::AddTask(t) => engine
            .add_task_as(TaskId(edit.id), t)
            .await
            .map(CommandOutput::Task),
        command => engine.exec(command).await,
    }
}

/// Written aside, then renamed over. A failure is logged: the edit still runs.
fn save(path: &Path, edits: &[Edit]) {
    let write = || -> std::io::Result<()> {
        if edits.is_empty() {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(edits)?)?;
        std::fs::rename(&tmp, path)
    };
    if let Err(e) = write() {
        eprintln!("velvet: couldn't store the waiting edits: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineConfig;
    use crate::model::{ListKey, NewTask};
    use crate::sync::SyncConfig;
    use std::time::Duration;

    fn add(title: &str) -> Command {
        Command::AddTask(NewTask {
            list: ListKey::MyTasks,
            parent: None,
            title: title.into(),
            details: String::new(),
            when: None,
            deadline: None,
            starred: false,
            repeat: None,
            nag: None,
            priority: None,
            tags: vec![],
        })
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("velvet-waiting-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    async fn open(dir: &Path) -> (Engine, WaitingEdits) {
        let cfg = EngineConfig { tz: chrono_tz::UTC };
        let engine = Engine::open_sqlite(dir.into(), cfg).await.unwrap();
        let waiting = WaitingEdits::open(dir, &engine).await;
        (engine, waiting)
    }

    fn titles(e: &Engine) -> Vec<String> {
        let mut t: Vec<_> = e
            .snapshot()
            .tasks
            .values()
            .map(|t| t.title.clone())
            .collect();
        t.sort();
        t
    }

    #[tokio::test]
    async fn an_edit_made_during_a_sync_survives_a_kill() {
        // A server that takes the request and never answers.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let (tx, reached) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut open = Vec::new();
            for s in server.incoming() {
                open.push(s);
                if tx.send(()).is_err() {
                    return;
                }
            }
        });
        let dir = temp_dir();
        let (engine, waiting) = open(&dir).await;
        waiting.exec(&engine, add("before")).await.unwrap();
        assert!(!dir.join(FILE).exists(), "stored without a sync");

        let sync = async {
            let _hold = waiting.hold();
            let _ = engine
                .sync(SyncConfig {
                    url,
                    client_id: Uuid::new_v4(),
                    secret: vec![1; 32],
                    avoid_snapshots: true,
                })
                .await;
            panic!("the sync ended");
        };
        // What a kill leaves is what is on disk now: copied, then opened.
        let after = temp_dir();
        let edit = async {
            while reached.try_recv().is_err() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let run = waiting.exec(&engine, add("during"));
            assert!(
                tokio::time::timeout(Duration::from_millis(300), run)
                    .await
                    .is_err(),
                "the edit didn't wait"
            );
            for f in std::fs::read_dir(&dir).unwrap() {
                let f = f.unwrap();
                // SQLite makes this one again, and Windows locks it.
                if f.file_name().to_string_lossy().ends_with("-shm") {
                    continue;
                }
                std::fs::copy(f.path(), after.join(f.file_name())).unwrap();
            }
        };
        tokio::select! { _ = sync => {}, _ = edit => {} }

        let (engine, _) = open(&after).await;
        assert_eq!(titles(&engine), ["before", "during"]);
        assert!(!after.join(FILE).exists());
    }

    #[tokio::test]
    async fn an_edit_that_ran_but_stayed_stored_adds_nothing() {
        let dir = temp_dir();
        let gone = Edit {
            command: Command::Complete {
                id: TaskId(Uuid::new_v4()),
            },
            id: Uuid::new_v4(),
        };
        let edit = Edit {
            command: add("once"),
            id: Uuid::new_v4(),
        };
        for _ in 0..2 {
            save(&dir.join(FILE), &[gone.clone(), edit.clone()]);
            let (engine, _) = open(&dir).await;
            assert_eq!(titles(&engine), ["once"]);
            assert!(!dir.join(FILE).exists());
        }
    }

    #[tokio::test]
    async fn a_held_edit_is_gone_from_the_file_once_it_ran() {
        let dir = temp_dir();
        let (engine, waiting) = open(&dir).await;
        let _hold = waiting.hold();
        waiting.exec(&engine, add("a")).await.unwrap();
        assert!(!dir.join(FILE).exists());
        assert_eq!(titles(&engine), ["a"]);
    }
}
