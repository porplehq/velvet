//! `velvet`: development CLI over the velvet-core engine.

mod account_cmd;
mod files;
mod prompt;
mod taskrc;

use account_cmd::{LocalTasks, LoginArgs, LoginMode, SyncMode};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use clap::{CommandFactory, Parser, Subcommand};
use files::create_data_dir;
use std::path::{Path, PathBuf};
use velvet_core::agenda::{self, AgendaKind, AgendaRow};
use velvet_core::engine::{Command, CommandOutput, Engine, EngineConfig};
use velvet_core::import::{ImportNoteKind, ImportOptions, ImportSource, ImportSummary};
use velvet_core::index::Index;
use velvet_core::join::JoinMode;
use velvet_core::search::{SearchIn, SearchQuery, SearchStatus, search};
use velvet_core::views;
use velvet_core::{
    Heading, ListKey, MoveTo, NewTask, RepeatRule, SortMode, TaskId, TaskItem, TaskPatch,
    TaskStatus, VelvetError, When,
};

const MIN_ID_PREFIX: usize = 6;

#[derive(Parser)]
#[command(name = "velvet", version, about = "Velvet development CLI")]
struct Cli {
    /// Data directory.
    #[arg(long, env = "VELVET_DATA", global = true)]
    data: Option<PathBuf>,
    /// Print view models and outputs as JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum ImportApp {
    /// JSON: the lists that Microsoft Graph gives, each with its `tasks`.
    MicrosoftToDo,
}

#[derive(Subcommand)]
enum Cmd {
    /// List all lists.
    Lists,
    /// Show a list (default: My Tasks).
    Show {
        list: Option<String>,
    },
    /// Show starred tasks.
    Starred,
    /// Find tasks whose title has every word (open ones, in every list).
    Search {
        /// Can be left out with --priority or --tag.
        #[arg(required_unless_present_any = ["priorities", "tags"])]
        text: Vec<String>,
        /// Search completed tasks instead of open ones.
        #[arg(long, conflicts_with = "all")]
        completed: bool,
        /// Search open and completed tasks.
        #[arg(long)]
        all: bool,
        /// Search details too.
        #[arg(long)]
        details: bool,
        /// Search only this list (repeatable).
        #[arg(long = "list")]
        lists: Vec<String>,
        /// Only tasks with this priority: H, M, L, none, or a value of your
        /// own from Taskwarrior (repeatable: any of them).
        #[arg(long = "priority", value_name = "PRIORITY")]
        priorities: Vec<String>,
        /// Only tasks with this tag (repeatable: any of them).
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
    },
    /// Show tasks with a date or deadline by day: Past, Today and the next days.
    Agenda {
        /// How many days after today to show (with --json too).
        #[arg(long, default_value_t = 14)]
        days: u32,
    },
    /// Add a task.
    Add {
        title: String,
        #[arg(long)]
        list: Option<String>,
        #[arg(long)]
        parent: Option<String>,
        #[arg(long, default_value = "")]
        details: String,
        /// YYYY-MM-DD or YYYY-MM-DDTHH:MM (local time).
        #[arg(long)]
        date: Option<String>,
        /// YYYY-MM-DD.
        #[arg(long)]
        deadline: Option<String>,
        #[arg(long)]
        star: bool,
        #[arg(long)]
        repeat: Option<String>,
        /// Keep reminding every this many minutes (5 to 1440) until done, on
        /// Android. Needs --date.
        #[arg(long, value_name = "MINUTES")]
        nag: Option<u32>,
        /// H, M or L (Taskwarrior's priority).
        #[arg(long)]
        priority: Option<String>,
        /// Add this tag (repeatable).
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
    },
    /// Edit a task.
    Edit {
        id: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        details: Option<String>,
        #[arg(long, conflicts_with = "no_date")]
        date: Option<String>,
        #[arg(long)]
        no_date: bool,
        /// YYYY-MM-DD.
        #[arg(long, conflicts_with = "no_deadline")]
        deadline: Option<String>,
        #[arg(long)]
        no_deadline: bool,
        #[arg(long, conflicts_with = "unstar")]
        star: bool,
        #[arg(long)]
        unstar: bool,
        #[arg(long, conflicts_with = "no_repeat")]
        repeat: Option<String>,
        #[arg(long)]
        no_repeat: bool,
        /// Keep reminding every this many minutes (5 to 1440) until done, on
        /// Android. Needs a date.
        #[arg(long, value_name = "MINUTES", conflicts_with = "no_nag")]
        nag: Option<u32>,
        #[arg(long)]
        no_nag: bool,
        /// H, M or L (Taskwarrior's priority).
        #[arg(long, conflicts_with = "no_priority")]
        priority: Option<String>,
        #[arg(long)]
        no_priority: bool,
        /// Add this tag (repeatable).
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        /// Remove this tag (repeatable).
        #[arg(long = "no-tag", value_name = "TAG")]
        no_tags: Vec<String>,
    },
    Done {
        id: String,
    },
    Undone {
        id: String,
    },
    Rm {
        id: String,
    },
    /// Move a task to another list, parent or position.
    Mv {
        id: String,
        #[arg(long)]
        list: Option<String>,
        #[arg(long, conflicts_with = "top")]
        parent: Option<String>,
        #[arg(long)]
        top: bool,
        #[arg(long)]
        after: Option<String>,
    },
    ClearCompleted {
        list: Option<String>,
    },
    Undo,
    /// List all tags with their open and total tasks, or rename or delete one.
    Tags {
        #[command(subcommand)]
        cmd: Option<TagsCmd>,
    },
    /// Set a list's sort (my_order, date, deadline, priority, starred_recently or title), or Starred's.
    Sort {
        #[arg(required_unless_present = "starred")]
        list: Option<String>,
        #[arg(required_unless_present = "starred")]
        mode: Option<String>,
        /// Set Starred's sort instead: starred_recently, date, deadline, priority or title.
        #[arg(long, value_name = "MODE", conflicts_with_all = ["list", "mode"])]
        starred: Option<String>,
    },
    ListCreate {
        name: String,
    },
    ListRename {
        list: String,
        name: String,
    },
    ListDelete {
        list: String,
    },
    /// Sync with the server, through this device's session (or `VELVET_TOKEN`).
    Sync {
        /// After "this server's tasks don't match": take the server's tasks
        /// and add this device's unsynced changes on top.
        #[arg(long, conflicts_with = "keep_server")]
        rejoin: bool,
        /// After "this server's tasks don't match": discard this device's
        /// tasks and take the server's.
        #[arg(long)]
        keep_server: bool,
    },
    /// Sign in to a Velvet server. Asks for the password, then the encryption
    /// key (24 words or the key) unless this device has it; an empty key
    /// answer on an account with no tasks creates a key and shows its words.
    Login {
        /// The server. Default: the saved one.
        #[arg(long)]
        server: Option<String>,
        /// The account's email. Default: asked.
        #[arg(long)]
        email: Option<String>,
        /// Read the key from piped stdin (for scripts); needs --email. The
        /// password is then typed on the terminal. With no terminal at all,
        /// stdin's first line is the password and the next line the key.
        #[arg(long)]
        key_stdin: bool,
        /// This device's name in the account's device list.
        #[arg(long)]
        device_name: Option<String>,
        /// Upload this device's tasks to an account with no tasks on this server.
        #[arg(long, conflicts_with_all = ["merge", "keep_server", "rejoin"])]
        upload: bool,
        /// Keep both sides' tasks.
        #[arg(long, conflicts_with_all = ["keep_server", "rejoin"])]
        merge: bool,
        /// Discard this device's tasks and take the server's.
        #[arg(long, conflicts_with = "rejoin")]
        keep_server: bool,
        /// Same account, new history: take the server's tasks and add this
        /// device's unsynced changes on top.
        #[arg(long)]
        rejoin: bool,
        /// Another account than this device's last: add this device's tasks
        /// to it, and keep both if it has some, without asking.
        #[arg(long, conflicts_with_all = ["keep_server", "remove_local_tasks"])]
        add_local_tasks: bool,
        /// Another account than this device's last: remove this device's tasks
        /// first, without asking.
        #[arg(long, conflicts_with_all = ["upload", "merge", "rejoin"])]
        remove_local_tasks: bool,
    },
    /// Sign out: revokes this device's session. The tasks and the key stay,
    /// so signing back in needs only the password.
    Logout {
        /// Also delete this device's tasks, key and settings.
        #[arg(long)]
        remove_data: bool,
        /// Don't ask before removing data.
        #[arg(long)]
        yes: bool,
    },
    /// Set up this device with a setup code from a signed-in device
    /// (`velvet pair` there, or Settings → Account and devices → Set up another device).
    /// No password or key to type: choose the number shown on that device.
    Join {
        /// The code. Leave it out (or `-`) to paste it at a hidden prompt:
        /// arguments are visible to other users and in shell history.
        code: Option<String>,
        /// This device's name in the account's device list.
        #[arg(long)]
        device_name: Option<String>,
        /// Keep both sides' tasks.
        #[arg(long, conflicts_with_all = ["keep_server", "rejoin"])]
        merge: bool,
        /// Discard this device's tasks and take the server's.
        #[arg(long, conflicts_with = "rejoin")]
        keep_server: bool,
        /// Same tasks under a new key: take the server's tasks and add this
        /// device's unsynced changes on top.
        #[arg(long)]
        rejoin: bool,
        /// Another account than this device's last: add this device's tasks
        /// to it, and keep both if it has some, without asking.
        #[arg(long, conflicts_with_all = ["keep_server", "remove_local_tasks"])]
        add_local_tasks: bool,
        /// Another account than this device's last: remove this device's tasks
        /// first, without asking.
        #[arg(long, conflicts_with_all = ["merge", "rejoin"])]
        remove_local_tasks: bool,
    },
    /// Link another device: shows a setup code for it (`velvet join` there),
    /// then asks for the number that it shows. The code works once, for 10
    /// minutes, while this runs.
    Pair,
    /// Show the account this device is signed in to (never the key), or
    /// delete it.
    Account {
        #[command(subcommand)]
        cmd: Option<AccountCmd>,
    },
    /// Change the account's password. Every other device and token is
    /// signed out, except those kept with `--keep`.
    Password {
        /// The id (from `velvet devices`) of a device or token to keep signed
        /// in. Repeatable.
        #[arg(long = "keep", value_name = "ID")]
        keep: Vec<i64>,
    },
    /// List the account's devices and tokens (`*` is this device), or sign
    /// one out.
    Devices {
        #[command(subcommand)]
        cmd: Option<DevicesCmd>,
    },
    /// Create or remove agent tokens (for `VELVET_TOKEN`).
    Token {
        #[command(subcommand)]
        cmd: TokenCmd,
    },
    /// Show or replace the encryption key.
    Key {
        #[command(subcommand)]
        cmd: KeyCmd,
    },
    /// Set up Taskwarrior as a device: makes it an agent token (`sync`
    /// only, never expiring), writes its settings to `taskwarrior.rc` in the
    /// data dir, and offers to add an `include` line for it to your taskrc.
    /// Run it again to replace the token; the earlier one is removed.
    Taskwarrior {
        /// Print the three settings instead of writing `taskwarrior.rc` (for
        /// a Taskwarrior on another machine, or in WSL). They hold the
        /// token and the key. A `taskwarrior.rc` already here is updated
        /// too, so it keeps working.
        #[arg(long, conflicts_with = "yes")]
        print: bool,
        /// Answer yes: add the include line to the taskrc, or with
        /// `--repair` tasks that this account never had.
        #[arg(long)]
        yes: bool,
        /// Get a Taskwarrior that can't sync any more ("410 Gone", or "out
        /// of sync") going again, after the server was restored from a
        /// backup or lost your tasks. Nothing is lost: later edits win, and
        /// Taskwarrior's old database is kept.
        #[arg(long, conflicts_with = "print")]
        repair: bool,
    },
    /// Show the sync server. To use another one, run `velvet login --server <url>`.
    Server {
        /// Not set here: `velvet server <url>` says to use `velvet login --server <url>`.
        #[arg(hide = true)]
        url: Option<String>,
    },
    ImportGoogle {
        file: PathBuf,
    },
    /// Print every record as a Velvet backup, or with `--taskwarrior` the
    /// tasks in `task export` format (without `id` and `urgency`).
    Export {
        /// Write to this new file instead. Safer than `>`: Windows PowerShell
        /// garbles what it redirects.
        file: Option<PathBuf>,
        #[arg(long)]
        taskwarrior: bool,
    },
    /// Bring a `velvet export` backup back into an empty device that isn't
    /// signed in.
    Restore {
        file: PathBuf,
    },
    /// Add the tasks of a `task export` file that are not here yet; tasks
    /// already here are left as they are.
    ImportTaskwarrior {
        file: PathBuf,
        /// Do not ask first.
        #[arg(long)]
        yes: bool,
    },
    /// Add the tasks of another to-do app that are not here yet; tasks already
    /// here are left as they are. Shows what it would do and asks first.
    Import {
        app: ImportApp,
        file: PathBuf,
        /// Import completed tasks too.
        #[arg(long)]
        completed: bool,
        /// Do not ask first.
        #[arg(long)]
        yes: bool,
    },
    Reminders {
        #[arg(long, default_value_t = 24)]
        hours: i64,
    },
}

#[derive(Subcommand)]
enum TagsCmd {
    /// Rename a tag on every open and completed task.
    Rename {
        tag: String,
        name: String,
        /// If the new name is a tag already, make the two one.
        #[arg(long)]
        merge: bool,
    },
    /// Remove a tag from every open and completed task. The tasks stay.
    Delete { tag: String },
}

#[derive(Subcommand)]
enum AccountCmd {
    /// Delete the account and its tasks on the server. This device keeps
    /// its tasks and its key. Asks for the password.
    Delete {
        /// Don't ask before deleting.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum DevicesCmd {
    /// Sign a device or token out (its id from `velvet devices`).
    Revoke { id: i64 },
}

#[derive(Subcommand)]
enum TokenCmd {
    /// Create an agent token and print it once, with the settings an agent
    /// needs besides the key.
    Create {
        /// What the token is for (1 to 100 characters).
        name: String,
        /// A scope besides `sync` (always included): account:read,
        /// devices:write, tokens:write. Repeatable.
        #[arg(long = "scope", value_name = "SCOPE")]
        scopes: Vec<String>,
        /// 30 or 90 (days), or a date (YYYY-MM-DD): the last day the token
        /// works, in your local time. Default: never.
        #[arg(long)]
        expires: Option<String>,
    },
    /// Remove an agent token (its id from `velvet devices`).
    Rm { id: i64 },
}

#[derive(Subcommand)]
enum KeyCmd {
    /// Print the encryption key (24 words). Anyone who sees it can read
    /// your tasks, so it needs `--yes-show-key`.
    Show {
        #[arg(long)]
        yes_show_key: bool,
        /// The 43-character form (for Taskwarrior's sync.encryption_secret).
        #[arg(long)]
        raw: bool,
    },
    /// Replace the encryption key: uploads this device's tasks under a new
    /// one and shows its words. Other devices are signed out. Protects
    /// future data only.
    Rotate {
        /// Drop a key replacement that didn't finish.
        #[arg(long, conflicts_with = "yes")]
        abort: bool,
        /// Don't ask before replacing the key.
        #[arg(long)]
        yes: bool,
    },
}

/// The command line. `--json` is global, which clap's `conflicts_with` on a
/// subcommand's argument doesn't see, so `--print` checks it here.
fn parse() -> Result<Cli, clap::Error> {
    let cli = Cli::try_parse()?;
    if cli.json && matches!(cli.cmd, Cmd::Taskwarrior { print: true, .. }) {
        return Err(Cli::command().error(
            clap::error::ErrorKind::ArgumentConflict,
            "the argument '--print' cannot be used with '--json'",
        ));
    }
    Ok(cli)
}

/// Windows gives the main thread 1 MB of stack, and a debug build needs about
/// that much only to read the command line. This is what Linux gives.
const STACK: usize = 8 << 20;

fn main() {
    let velvet = std::thread::Builder::new().stack_size(STACK).spawn(start);
    if velvet.expect("start a thread").join().is_err() {
        // It has printed its panic; this is the code for one.
        std::process::exit(101);
    }
}

fn start() {
    let cli = match parse() {
        Ok(c) => c,
        Err(e) => {
            let code = i32::from(e.use_stderr());
            let _ = e.print();
            std::process::exit(code);
        }
    };
    let json = cli.json;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    if let Err(e) = rt.block_on(run(cli)) {
        let msg = format!("{e:#}");
        if json {
            eprintln!("{}", serde_json::json!({ "error": msg }));
        } else {
            eprintln!("error: {msg}");
        }
        std::process::exit(1);
    }
}

fn data_dir(cli: &Cli) -> Result<PathBuf> {
    if let Some(d) = &cli.data {
        return Ok(d.clone());
    }
    let dirs = directories::BaseDirs::new().context("cannot determine the platform data dir")?;
    Ok(dirs.data_dir().join("velvet-cli"))
}

fn print_json<T: serde::Serialize>(v: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(v)?);
    Ok(())
}

async fn run(cli: Cli) -> Result<()> {
    let dir = data_dir(&cli)?;
    let json = cli.json;
    // Commands that set the server again are the way out of a damaged
    // setting. Commands that need the server stop; local ones only warn.
    if files::server_setting_damaged(&dir) {
        let sets_server = matches!(cli.cmd, Cmd::Login { .. } | Cmd::Logout { .. });
        let needs_server = matches!(
            cli.cmd,
            Cmd::Sync { .. }
                | Cmd::Join { .. }
                | Cmd::Pair
                | Cmd::Account { .. }
                | Cmd::Password { .. }
                | Cmd::Devices { .. }
                | Cmd::Token { .. }
                | Cmd::Key { .. }
                | Cmd::Taskwarrior { .. }
                | Cmd::Server { .. }
        );
        if needs_server && !sets_server {
            bail!("the server setting is unreadable: run `velvet login --server <url>`");
        }
        if !sets_server {
            eprintln!(
                "warning: the server setting is unreadable: run `velvet login --server <url>`"
            );
        }
    }
    match cli.cmd {
        Cmd::Server { url: None } => {
            let server = account_cmd::shown_server(&dir).ok_or_else(no_server)?;
            if json {
                print_json(&serde_json::json!({ "server": server.as_str() }))
            } else {
                println!("{server}");
                Ok(())
            }
        }
        Cmd::Server { url: Some(_) } => Err(account_cmd::server_change_refused(&dir)),
        Cmd::Logout { remove_data, yes } => account_cmd::logout(&dir, json, remove_data, yes).await,
        Cmd::Pair => account_cmd::pair(&dir, json).await,
        Cmd::Account { cmd: None } => account_cmd::account(&dir, json).await,
        Cmd::Account {
            cmd: Some(AccountCmd::Delete { yes }),
        } => account_cmd::account_delete(&dir, json, yes).await,
        Cmd::Password { keep } => account_cmd::password(&dir, json, &keep).await,
        Cmd::Devices { cmd: None } => account_cmd::devices(&dir, json).await,
        Cmd::Devices {
            cmd: Some(DevicesCmd::Revoke { id }),
        } => account_cmd::devices_revoke(&dir, json, id).await,
        Cmd::Token {
            cmd:
                TokenCmd::Create {
                    name,
                    scopes,
                    expires,
                },
        } => account_cmd::token_create(&dir, json, &name, &scopes, expires.as_deref()).await,
        Cmd::Token {
            cmd: TokenCmd::Rm { id },
        } => account_cmd::token_rm(&dir, json, id).await,
        Cmd::Key {
            cmd: KeyCmd::Show { yes_show_key, raw },
        } => account_cmd::key_show(&dir, json, yes_show_key, raw),
        Cmd::Taskwarrior {
            print,
            yes,
            repair: false,
        } => account_cmd::taskwarrior(&dir, json, print, yes).await,
        cmd => {
            create_data_dir(&dir)?;
            let cfg = EngineConfig::local();
            let engine = Engine::open_sqlite(dir.clone(), cfg).await?;
            run_engine(&engine, &dir, json, cmd).await?;
            // After a sync, what a server restored from a backup may need.
            let limit = std::time::Duration::from_secs(10);
            engine.finish_reading(limit).await;
            Ok(())
        }
    }
}

/// Writes `text` to a file that isn't there yet.
fn write_new(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create_new(file)?;
    writeln!(f, "{text}")?;
    f.sync_all()
}

async fn run_engine(engine: &Engine, dir: &Path, json: bool, cmd: Cmd) -> Result<()> {
    let idx = engine.snapshot();
    let tz = idx.tz;
    let now = Utc::now();
    let today = now.with_timezone(&tz).date_naive();
    let exec = |c: Command| async move { engine.exec(c).await };
    // Runs a command and prints its output.
    let report = |out: CommandOutput, human: &str| -> Result<()> {
        if json {
            print_json(&out)
        } else {
            match out {
                CommandOutput::Task(id) => println!("{id}"),
                _ => println!("{human}"),
            }
            Ok(())
        }
    };
    match cmd {
        Cmd::Lists => {
            let lists = views::lists(&idx, today, now);
            if json {
                return print_json(&lists);
            }
            for l in lists {
                println!("{} ({})", l.name, l.open_count);
            }
        }
        Cmd::Show { list } => {
            let key = match list {
                Some(l) => resolve_list(&idx, &l)?,
                None => ListKey::MyTasks,
            };
            let view = views::list_view(&idx, &key, today, now)?;
            if json {
                return print_json(&view);
            }
            for node in &view.open {
                if let Some(h) = &node.heading {
                    println!("{}", views::heading_label(h, today));
                }
                println!("{}", format_task(&node.task, tz));
                for sub in &node.subtasks {
                    println!("  {}", format_task(sub, tz));
                }
            }
            if !view.completed.is_empty() {
                println!("Completed ({})", view.completed.len());
                for t in &view.completed {
                    println!("{}", format_task(t, tz));
                }
            }
        }
        Cmd::Starred => {
            let view = views::starred(&idx, today, now);
            if json {
                return print_json(&view);
            }
            for node in &view.open {
                if let Some(h) = &node.heading {
                    println!("{}", views::heading_label(h, today));
                }
                println!("{}", format_task(&node.task, tz));
            }
        }
        Cmd::Search {
            text,
            completed,
            all,
            details,
            lists,
            priorities,
            tags,
        } => {
            let query = SearchQuery {
                text: text.join(" "),
                status: match (completed, all) {
                    (true, _) => SearchStatus::Completed,
                    (_, true) => SearchStatus::Both,
                    _ => SearchStatus::Open,
                },
                fields: if details {
                    SearchIn::TitleAndDetails
                } else {
                    SearchIn::Title
                },
                lists: (!lists.is_empty())
                    .then(|| lists.iter().map(|l| resolve_list(&idx, l)).collect())
                    .transpose()?,
                priorities: (!priorities.is_empty()).then(|| {
                    let stored = |p: String| (p != "none").then_some(p);
                    priorities.into_iter().map(stored).collect()
                }),
                tags: (!tags.is_empty())
                    .then(|| tags.iter().map(|t| existing_tag(&idx, t)).collect()),
            };
            let result = search(&idx, &query, today, now);
            if json {
                return print_json(&result);
            }
            if result.groups.is_empty() {
                println!("No tasks match");
                if result.more_in_completed {
                    println!("Completed tasks match: add --all");
                }
                if result.more_in_details {
                    println!("Details match: add --details");
                }
            }
            for (i, group) in result.groups.iter().enumerate() {
                if i > 0 {
                    println!();
                }
                println!("{} ({})", group.list.name, group.count);
                for hit in group.open.iter().chain(&group.completed) {
                    match &hit.parent_title {
                        Some(p) => println!("{} (in {p})", format_task(&hit.task, tz)),
                        None => println!("{}", format_task(&hit.task, tz)),
                    }
                }
            }
        }
        Cmd::Agenda { days } => {
            let mut view = agenda::agenda(&idx, today, now);
            // Past and Today always; later days up to `days` after today.
            let last = today
                .checked_add_days(chrono::Days::new(days.into()))
                .unwrap_or(NaiveDate::MAX);
            for g in &mut view.days {
                g.rows.retain(|r| r.day <= last);
            }
            view.days
                .retain(|g| g.heading == Heading::Today || !g.rows.is_empty());
            if json {
                return print_json(&view);
            }
            for g in &view.days {
                println!("{}", views::heading_label(&g.heading, today));
                if g.heading == Heading::Today && g.rows.is_empty() {
                    println!("Nothing today");
                }
                for r in &g.rows {
                    println!("{}", format_agenda_row(r, g.heading == Heading::Past, tz));
                }
            }
        }
        Cmd::Add {
            title,
            list,
            parent,
            details,
            date,
            deadline,
            star,
            repeat,
            nag,
            priority,
            tags,
        } => {
            let parent = parent.map(|p| resolve_id(&idx, &p)).transpose()?;
            let list = match (list, parent) {
                (Some(l), _) => resolve_list(&idx, &l)?,
                (None, Some(p)) => idx
                    .task(p)
                    .map(|t| t.list.clone())
                    .ok_or_else(|| anyhow!("no task matches the parent"))?,
                (None, None) => ListKey::MyTasks,
            };
            let out = exec(Command::AddTask(NewTask {
                list,
                parent,
                title,
                details,
                when: date.map(|d| parse_when(&d, tz)).transpose()?,
                deadline: deadline.map(|d| parse_deadline(&d)).transpose()?,
                starred: star,
                repeat: repeat.map(|r| RepeatRule::from_rrule(&r, tz)).transpose()?,
                nag,
                priority,
                tags,
            }))
            .await?;
            report(out, "added")?;
        }
        Cmd::Edit {
            id,
            title,
            details,
            date,
            no_date,
            deadline,
            no_deadline,
            star,
            unstar,
            repeat,
            no_repeat,
            nag,
            no_nag,
            priority,
            no_priority,
            tags,
            no_tags,
        } => {
            let id = resolve_id(&idx, &id)?;
            if let Some(t) = tags.iter().map(|t| bare_tag(t)).find(|t| {
                let mut removed = no_tags.iter().map(|r| bare_tag(r));
                removed.any(|r| r == *t)
            }) {
                bail!("the tag \"{t}\" is in both --tag and --no-tag");
            }
            let patch = TaskPatch {
                title,
                details,
                when: if no_date {
                    Some(None)
                } else {
                    date.map(|d| parse_when(&d, tz).map(Some)).transpose()?
                },
                deadline: if no_deadline {
                    Some(None)
                } else {
                    deadline.map(|d| parse_deadline(&d).map(Some)).transpose()?
                },
                starred: if star {
                    Some(true)
                } else if unstar {
                    Some(false)
                } else {
                    None
                },
                repeat: if no_repeat {
                    Some(None)
                } else {
                    repeat
                        .map(|r| RepeatRule::from_rrule(&r, tz).map(Some))
                        .transpose()?
                },
                nag: if no_nag { Some(None) } else { nag.map(Some) },
                priority: if no_priority {
                    Some(None)
                } else {
                    priority.map(Some)
                },
                add_tags: tags,
                remove_tags: no_tags.iter().map(|t| existing_tag(&idx, t)).collect(),
            };
            report(exec(Command::UpdateTask { id, patch }).await?, "updated")?;
        }
        Cmd::Done { id } => {
            let id = resolve_id(&idx, &id)?;
            report(exec(Command::Complete { id }).await?, "done")?;
        }
        Cmd::Undone { id } => {
            let id = resolve_id(&idx, &id)?;
            report(exec(Command::Uncomplete { id }).await?, "reopened")?;
        }
        Cmd::Rm { id } => {
            let id = resolve_id(&idx, &id)?;
            report(exec(Command::DeleteTask { id }).await?, "deleted")?;
        }
        Cmd::Mv {
            id,
            list,
            parent,
            top,
            after,
        } => {
            let id = resolve_id(&idx, &id)?;
            let current = idx
                .task(id)
                .ok_or_else(|| anyhow!("no task matches"))?
                .clone();
            let parent_id = parent.map(|p| resolve_id(&idx, &p)).transpose()?;
            let after = after.map(|a| resolve_id(&idx, &a)).transpose()?;
            let list = match (list, parent_id) {
                (Some(l), _) => resolve_list(&idx, &l)?,
                (None, Some(p)) => idx.task(p).map(|t| t.list.clone()).unwrap_or(current.list),
                (None, None) => current.list,
            };
            let parent = if top {
                None
            } else {
                parent_id.or_else(|| keep_parent(&idx, id, &list))
            };
            let to = MoveTo {
                list,
                parent,
                after,
            };
            report(exec(Command::MoveTask { id, to }).await?, "moved")?;
        }
        Cmd::ClearCompleted { list } => {
            let list = match list {
                Some(l) => resolve_list(&idx, &l)?,
                None => ListKey::MyTasks,
            };
            report(
                exec(Command::DeleteCompleted { list }).await?,
                "completed tasks cleared",
            )?;
        }
        Cmd::Tags { cmd: None } => {
            let tags = views::tags(&idx);
            if json {
                return print_json(&tags);
            }
            if tags.is_empty() {
                println!("No tags");
            }
            for t in tags {
                println!(
                    "#{} ({} open, {} total)",
                    t.name, t.open_count, t.total_count
                );
            }
        }
        Cmd::Tags {
            cmd: Some(TagsCmd::Rename { tag, name, merge }),
        } => {
            let tag = existing_tag(&idx, &tag);
            let out = exec(Command::RenameTag { tag, name, merge }).await;
            if let Err(e @ VelvetError::DuplicateTagName(_)) = &out {
                bail!("{e}; add --merge to make them one");
            }
            report(out?, "tag renamed")?;
        }
        Cmd::Tags {
            cmd: Some(TagsCmd::Delete { tag }),
        } => {
            let tag = existing_tag(&idx, &tag);
            report(exec(Command::DeleteTag { tag }).await?, "tag deleted")?;
        }
        Cmd::Sort {
            list,
            mode,
            starred,
        } => {
            let parse = |mode: &str| -> Result<SortMode> {
                Ok(match mode.trim() {
                    "my_order" => SortMode::MyOrder,
                    "date" => SortMode::Date,
                    "deadline" => SortMode::Deadline,
                    "priority" => SortMode::Priority,
                    "starred_recently" => SortMode::StarredRecently,
                    "title" => SortMode::Title,
                    _ => bail!(
                        "unknown sort; use my_order, date, deadline, priority, starred_recently or title"
                    ),
                })
            };
            let cmd = match (starred, list, mode) {
                (Some(mode), _, _) => Command::SetStarredSort {
                    sort: parse(&mode)?,
                },
                (None, Some(list), Some(mode)) => Command::SetListSort {
                    list: resolve_list(&idx, &list)?,
                    sort: parse(&mode)?,
                },
                _ => bail!("give a list and a sort, or --starred and a sort"),
            };
            report(exec(cmd).await?, "sort set")?;
        }
        Cmd::Undo => {
            report(exec(Command::Undo).await?, "undone")?;
        }
        Cmd::ListCreate { name } => {
            report(exec(Command::CreateList { name }).await?, "list created")?;
        }
        Cmd::ListRename { list, name } => {
            let list = resolve_list(&idx, &list)?;
            report(
                exec(Command::RenameList { list, name }).await?,
                "list renamed",
            )?;
        }
        Cmd::ListDelete { list } => {
            let list = resolve_list(&idx, &list)?;
            report(exec(Command::DeleteList { list }).await?, "list deleted")?;
        }
        Cmd::Sync {
            rejoin,
            keep_server,
        } => {
            let mode = if rejoin {
                Some(SyncMode::Rejoin)
            } else if keep_server {
                Some(SyncMode::KeepServer)
            } else {
                None
            };
            match account_cmd::session_sync(dir).await? {
                Some(s) => account_cmd::sync(engine, dir, json, s, mode).await?,
                None if dir.join(files::ACCOUNT_FILE).exists() => {
                    bail!("This device is signed out. Run `velvet login`.")
                }
                None if mode.is_some() => {
                    bail!("--rejoin and --keep-server need a signed-in device. Run `velvet login`.")
                }
                None => bail!("This device isn't signed in. Run `velvet login`."),
            }
        }
        Cmd::Taskwarrior { yes, .. } => {
            account_cmd::taskwarrior_repair(engine, dir, json, yes).await?
        }
        Cmd::Login {
            server,
            email,
            key_stdin,
            device_name,
            upload,
            merge,
            keep_server,
            rejoin,
            add_local_tasks,
            remove_local_tasks,
        } => {
            let mode = if upload {
                Some(LoginMode::Upload)
            } else if merge {
                Some(LoginMode::Join(JoinMode::Merge))
            } else if keep_server {
                Some(LoginMode::Join(JoinMode::KeepRemote))
            } else if rejoin {
                Some(LoginMode::Join(JoinMode::Rejoin))
            } else {
                None
            };
            let args = LoginArgs {
                server,
                email,
                key_stdin,
                device_name,
                mode,
                key: None,
                paired: false,
                local: local_tasks(add_local_tasks, remove_local_tasks),
            };
            account_cmd::login(engine, dir, json, args).await?;
        }
        Cmd::Join {
            code,
            device_name,
            merge,
            keep_server,
            rejoin,
            add_local_tasks,
            remove_local_tasks,
        } => {
            let mode = if merge {
                Some(JoinMode::Merge)
            } else if keep_server {
                Some(JoinMode::KeepRemote)
            } else if rejoin {
                Some(JoinMode::Rejoin)
            } else {
                None
            };
            let local = local_tasks(add_local_tasks, remove_local_tasks);
            account_cmd::join(engine, dir, json, code, device_name, mode, local).await?;
        }
        Cmd::Key {
            cmd: KeyCmd::Rotate { abort: false, yes },
        } => account_cmd::key_rotate(engine, dir, json, yes).await?,
        Cmd::Key {
            cmd: KeyCmd::Rotate { abort: true, .. },
        } => account_cmd::key_rotate_abort(engine, dir, json).await?,
        Cmd::ImportGoogle { file } => {
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("cannot read {}", file.display()))?;
            match exec(Command::ImportGoogle { json: text }).await? {
                CommandOutput::Import(r) => {
                    if json {
                        return print_json(&serde_json::json!({
                            "lists_created": r.lists_created,
                            "tasks_created": r.tasks_created,
                            "tasks_updated": r.tasks_updated,
                            "skipped": r.skipped,
                            "repeats": r.repeats,
                        }));
                    }
                    println!(
                        "imported: {} lists created, {} tasks created, {} tasks updated, {} skipped",
                        r.lists_created, r.tasks_created, r.tasks_updated, r.skipped
                    );
                    if !r.repeats.is_empty() {
                        println!("Re-create these repeats by hand: {}", r.repeats.join(", "));
                    }
                }
                other => bail!("unexpected output: {other:?}"),
            }
        }
        Cmd::Export { file, taskwarrior } => {
            let cmd = if taskwarrior {
                Command::ExportTaskwarrior
            } else {
                Command::ExportJson
            };
            match exec(cmd).await? {
                CommandOutput::Export(s) => match file {
                    Some(file) => write_new(&file, &s)
                        .with_context(|| format!("cannot write {}", file.display()))?,
                    None => println!("{s}"),
                },
                other => bail!("unexpected output: {other:?}"),
            }
        }
        Cmd::Restore { file } => {
            let account = [
                files::SESSION_FILE,
                files::ACCOUNT_FILE,
                files::LAST_CLIENT_FILE,
                files::LAST_ACCOUNT_FILE,
            ];
            if account.iter().any(|f| dir.join(f).exists()) {
                bail!("this device has an account: restore needs an empty device");
            }
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("cannot read {}", file.display()))?;
            let done = engine.restore_backup(text).await?;
            if json {
                return print_json(&done);
            }
            println!(
                "restored: {} tasks, {} lists, {} deleted tasks",
                done.tasks, done.lists, done.deleted_tasks
            );
        }
        Cmd::ImportTaskwarrior { file, yes } => {
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("cannot read {}", file.display()))?;
            let CommandOutput::TwPreview(p) =
                exec(Command::PreviewTaskwarriorImport { json: text.clone() }).await?
            else {
                bail!("unexpected output");
            };
            if !json {
                println!(
                    "{} new tasks, {} already here, {} unreadable.",
                    p.new_tasks,
                    p.already_present,
                    p.unreadable.len()
                );
                for u in &p.unreadable {
                    println!("  skipped {u}");
                }
            }
            if !yes {
                if !prompt::stdin_is_terminal() {
                    bail!("Not asking without a terminal. Run again with --yes to import.");
                }
                let a = prompt::line(&format!("Add {} tasks? [y/N] ", p.new_tasks))?;
                if !matches!(a.to_ascii_lowercase().as_str(), "y" | "yes") {
                    println!("Nothing imported.");
                    return Ok(());
                }
            }
            let CommandOutput::TwPreview(done) =
                exec(Command::ImportTaskwarrior { json: text }).await?
            else {
                bail!("unexpected output");
            };
            if json {
                return print_json(&serde_json::json!({
                    "added": done.new_tasks,
                    "already_present": done.already_present,
                    "unreadable": done.unreadable,
                }));
            }
            println!(
                "Added {} tasks; {} were already here.",
                done.new_tasks, done.already_present
            );
        }
        Cmd::Import {
            app,
            file,
            completed,
            yes,
        } => {
            import(engine, json, app, &file, completed, yes).await?;
        }
        Cmd::Reminders { hours } => {
            let from = Utc::now();
            if hours < 0 {
                bail!("--hours must not be negative");
            }
            let to = chrono::Duration::try_hours(hours)
                .and_then(|d| from.checked_add_signed(d))
                .ok_or_else(|| anyhow!("--hours is too large"))?;
            let at = NaiveTime::from_hms_opt(9, 0, 0);
            let items = views::reminders(&idx, from, to, at);
            if json {
                return print_json(&items);
            }
            for r in &items {
                let when = r.fire_at.with_timezone(&tz).format("%Y-%m-%d %H:%M");
                let nag = r.nag.map(|m| format!(" (every {m} min)"));
                println!(
                    "{when} {} {}{}",
                    short_id(r.task),
                    r.title,
                    nag.unwrap_or_default()
                );
            }
        }
        Cmd::Server { .. }
        | Cmd::Logout { .. }
        | Cmd::Pair
        | Cmd::Account { .. }
        | Cmd::Password { .. }
        | Cmd::Devices { .. }
        | Cmd::Token { .. }
        | Cmd::Key {
            cmd: KeyCmd::Show { .. },
        } => {
            unreachable!("handled in run")
        }
    }
    Ok(())
}

fn no_server() -> anyhow::Error {
    anyhow!("no server set: run `velvet login --server <url>`")
}

/// The host (and port) of a server URL, for messages.
fn host_of(url: &velvet_core::sync::ServerUrl) -> &str {
    let rest = url.as_str().split_once("://").map_or("", |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or("")
}

/// What a sync did, in words.
fn sync_summary(outcome: &velvet_core::sync::SyncOutcome) -> &'static str {
    match (outcome.sent, outcome.changed) {
        (true, true) => "synced (changes sent and received)",
        (true, false) => "synced (changes sent)",
        (false, true) => "synced (changes received)",
        (false, false) => "synced (no changes)",
    }
}

/// Parent to keep when moving to `list` without `--parent`/`--top`: the
/// current parent only if the list is unchanged.
fn keep_parent(idx: &Index, id: TaskId, list: &ListKey) -> Option<TaskId> {
    let t = idx.task(id)?;
    (t.list == *list).then_some(t.parent).flatten()
}

fn short_id(id: TaskId) -> String {
    id.to_string().chars().take(8).collect()
}

fn format_when(d: &When, tz: Tz) -> String {
    match d {
        When::AllDay(date) => date.format("%Y-%m-%d").to_string(),
        When::At(at) => at.with_timezone(&tz).format("%Y-%m-%d %H:%M").to_string(),
    }
}

fn push_priority(s: &mut String, t: &TaskItem) {
    if let Some(p) = &t.priority {
        s.push_str(&format!(" [{}]", views::priority_label(p)));
    }
}

fn push_tags(s: &mut String, t: &TaskItem) {
    for tag in &t.tags {
        s.push_str(&format!(" #{tag}"));
    }
}

/// `id [ ] title [priority] (date) [due date] #tags [star]`.
fn format_task(t: &TaskItem, tz: Tz) -> String {
    let mut s = format!(
        "{} [{}] {}",
        short_id(t.id),
        if t.completed { "x" } else { " " },
        t.title
    );
    push_priority(&mut s, t);
    if let Some(d) = &t.when {
        s.push_str(&format!(" ({})", format_when(d, tz)));
    }
    if let Some(d) = t.deadline {
        s.push_str(&format!(" [due {}]", d.format("%Y-%m-%d")));
    }
    push_tags(&mut s, t);
    if t.starred {
        s.push_str(" \u{2605}");
    }
    s
}

/// `id [ ] [day] [time] [Deadline: ]title [priority] [due date] #tags [star] (list[ / parent])`;
/// the day only under Past, where rows of many days meet.
fn format_agenda_row(r: &AgendaRow, past: bool, tz: Tz) -> String {
    let t = &r.task;
    let mut s = format!("{} [ ] ", short_id(t.id));
    if past {
        s.push_str(&format!("{} ", r.day.format("%Y-%m-%d")));
    }
    match (r.kind, &t.when) {
        (AgendaKind::Date, Some(When::At(at))) => {
            s.push_str(&format!("{} ", at.with_timezone(&tz).format("%H:%M")));
        }
        (AgendaKind::Deadline, _) => s.push_str("Deadline: "),
        _ => {}
    }
    s.push_str(&t.title);
    push_priority(&mut s, t);
    if let (AgendaKind::Date, Some(d)) = (r.kind, t.deadline) {
        s.push_str(&format!(" [due {}]", d.format("%Y-%m-%d")));
    }
    push_tags(&mut s, t);
    if t.starred {
        s.push_str(" \u{2605}");
    }
    match &r.parent_title {
        Some(p) => s.push_str(&format!(" ({} / {p})", r.list_name)),
        None => s.push_str(&format!(" ({})", r.list_name)),
    }
    s
}

/// `YYYY-MM-DD` (all day) or `YYYY-MM-DDTHH:MM` (local time in `tz`).
fn parse_when(s: &str, tz: Tz) -> Result<When> {
    let bad = || anyhow!("invalid date; use YYYY-MM-DD or YYYY-MM-DDTHH:MM (zero-padded)");
    if let Some(d) = strict_date(s) {
        return Ok(When::AllDay(d));
    }
    if !s.is_char_boundary(10) || strict_date(&s[..10]).is_none() {
        return Err(bad());
    }
    let naive = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").map_err(|_| bad())?;
    let at: DateTime<Utc> = match tz.from_local_datetime(&naive) {
        LocalResult::Single(t) => t.with_timezone(&Utc),
        LocalResult::Ambiguous(..) => bail!("that local time is ambiguous (DST overlap)"),
        LocalResult::None => bail!("that local time does not exist in the time zone"),
    };
    Ok(When::At(at))
}

/// Exactly `YYYY-MM-DD`: 10 chars with `-` at 4 and 7, then a real date.
fn strict_date(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

fn parse_deadline(s: &str) -> Result<NaiveDate> {
    strict_date(s).ok_or_else(|| anyhow!("invalid deadline; use YYYY-MM-DD (zero-padded)"))
}

/// `--add-local-tasks` / `--remove-local-tasks` (clap keeps them exclusive).
fn local_tasks(add: bool, remove: bool) -> Option<LocalTasks> {
    if add {
        Some(LocalTasks::Add)
    } else if remove {
        Some(LocalTasks::Remove)
    } else {
        None
    }
}

fn resolve_list(idx: &Index, arg: &str) -> Result<ListKey> {
    let want = arg.trim().to_lowercase();
    let now = Utc::now();
    let today = now.with_timezone(&idx.tz).date_naive();
    let mut found = views::lists(idx, today, now)
        .into_iter()
        .filter(|l| l.name.to_lowercase() == want);
    match (found.next(), found.next()) {
        (None, _) => Err(anyhow!("no list named \"{}\"", arg.trim())),
        (Some(l), None) => Ok(l.key),
        (Some(_), Some(_)) => Err(anyhow!(
            "ambiguous list name \"{}\": several lists match",
            arg.trim()
        )),
    }
}

/// A tag as typed, without the `#` in front.
fn bare_tag(arg: &str) -> &str {
    arg.trim().trim_start_matches('#')
}

/// The name of a tag that is on tasks already. One from Taskwarrior can start
/// with a `#`, so a tag that is exactly `arg` comes first.
fn existing_tag(idx: &Index, arg: &str) -> String {
    let exact = views::tags(idx).iter().any(|t| t.name == arg);
    if exact { arg } else { bare_tag(arg) }.to_string()
}

fn resolve_id(idx: &Index, arg: &str) -> Result<TaskId> {
    resolve_prefix(
        idx.tasks
            .values()
            .filter(|t| t.status != TaskStatus::Deleted)
            .map(|t| t.id),
        arg,
    )
}

fn resolve_prefix(ids: impl Iterator<Item = TaskId>, arg: &str) -> Result<TaskId> {
    let prefix = arg.trim().to_lowercase();
    if prefix.len() < MIN_ID_PREFIX {
        bail!("task id must be at least {MIN_ID_PREFIX} characters");
    }
    let mut found = ids.filter(|id| id.to_string().starts_with(&prefix));
    match (found.next(), found.next()) {
        (None, _) => bail!("no task matches \"{prefix}\""),
        (Some(id), None) => Ok(id),
        (Some(_), Some(_)) => bail!("ambiguous id \"{prefix}\""),
    }
}

async fn import(
    engine: &Engine,
    json: bool,
    app: ImportApp,
    file: &Path,
    completed: bool,
    yes: bool,
) -> Result<()> {
    let data =
        std::fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))?;
    let source = match app {
        ImportApp::MicrosoftToDo => ImportSource::MicrosoftToDo,
    };
    let options = ImportOptions { completed };
    let preview = Command::PreviewImport {
        source,
        data: data.clone(),
        options,
    };
    let CommandOutput::Imported(p) = engine.exec(preview).await? else {
        bail!("unexpected output");
    };
    if !json {
        print_import(&p);
    }
    if !yes && p.tasks + p.lists_created > 0 {
        if !prompt::stdin_is_terminal() {
            bail!("Not asking without a terminal. Run again with --yes to import.");
        }
        let a = prompt::line(&format!("Add {} tasks? [y/N] ", p.tasks))?;
        if !matches!(a.to_ascii_lowercase().as_str(), "y" | "yes") {
            println!("Nothing imported.");
            return Ok(());
        }
    }
    let import = Command::ImportTasks {
        source,
        data,
        options,
    };
    let CommandOutput::Imported(done) = engine.exec(import).await? else {
        bail!("unexpected output");
    };
    if json {
        return print_json(&done);
    }
    println!("Added {} tasks.", done.tasks);
    Ok(())
}

/// What an import would do, with everything that doesn't come along.
fn print_import(p: &ImportSummary) {
    println!(
        "{} new tasks in {} lists, {} already here, {} completed left out.",
        p.tasks, p.lists, p.already_present, p.completed_left_out
    );
    for note in &p.notes {
        let what = match note.kind {
            ImportNoteKind::Repeat => "Repeats to set up by hand",
            ImportNoteKind::Deadline => "Deadline left out, as the task repeats",
            ImportNoteKind::Date => "Date can't be read",
            ImportNoteKind::Reminder => "Reminder left out",
            ImportNoteKind::StartDate => "Start date left out",
            ImportNoteKind::Status => "Imported as open",
            ImportNoteKind::SubtasksInDetails => "Subtasks put in the details, as the task repeats",
            ImportNoteKind::NewSubtasks => "New subtasks left out, as the task repeats",
            ImportNoteKind::Attachments => "Attachments left out",
            ImportNoteKind::Links => "Links left out",
            ImportNoteKind::Tags => "Tags left out",
            ImportNoteKind::SharedLists => "Shared lists, copied",
            ImportNoteKind::UnknownFields => "Unknown fields left out",
        };
        println!("  {what}: {}", note.items.join(", "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn ids() -> Vec<TaskId> {
        [
            "abcdef00-0000-0000-0000-000000000001",
            "abcdef11-0000-0000-0000-000000000002",
            "123456aa-0000-0000-0000-000000000003",
        ]
        .iter()
        .map(|s| TaskId(Uuid::parse_str(s).unwrap()))
        .collect()
    }

    #[test]
    fn unique_prefix_resolves() {
        let id = resolve_prefix(ids().into_iter(), "123456").unwrap();
        assert_eq!(id, ids()[2]);
        let full = resolve_prefix(ids().into_iter(), &ids()[0].to_string()).unwrap();
        assert_eq!(full, ids()[0]);
    }

    #[test]
    fn ambiguous_prefix_errors() {
        let e = resolve_prefix(ids().into_iter(), "abcdef").unwrap_err();
        assert!(e.to_string().contains("ambiguous id"), "{e}");
    }

    #[test]
    fn short_and_missing_prefixes_error() {
        let e = resolve_prefix(ids().into_iter(), "abcde").unwrap_err();
        assert!(e.to_string().contains("at least 6"), "{e}");
        let e = resolve_prefix(ids().into_iter(), "ffffff").unwrap_err();
        assert!(e.to_string().contains("no task matches"), "{e}");
    }

    #[test]
    fn parse_when_table() {
        let tz: Tz = chrono_tz::America::New_York;
        assert_eq!(
            parse_when("2026-06-01", tz).unwrap(),
            When::AllDay(NaiveDate::from_ymd_opt(2026, 6, 1).unwrap())
        );
        // 09:30 EDT = 13:30 UTC
        assert_eq!(
            parse_when("2026-06-01T09:30", tz).unwrap(),
            When::At(Utc.with_ymd_and_hms(2026, 6, 1, 13, 30, 0).unwrap())
        );
        let gap = parse_when("2026-03-08T02:30", tz).unwrap_err().to_string();
        assert!(gap.contains("does not exist"), "{gap}");
        let overlap = parse_when("2026-11-01T01:30", tz).unwrap_err().to_string();
        assert!(overlap.contains("ambiguous"), "{overlap}");
        for bad in [
            "",
            "tomorrow",
            "2026-13-01",
            "2026-06-01T25:00",
            "2026-06-01 09:30",
        ] {
            assert!(parse_when(bad, tz).is_err(), "{bad}");
        }
    }
}
