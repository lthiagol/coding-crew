//! `project init|show|check`, and how a call finds its project.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use coding_crew_core::config::{self, Config};
use coding_crew_core::store::{DATA_DIR, LOCK_FILE, WORK_DIR};
use coding_crew_core::task::SCHEMA_VERSION;
use coding_crew_core::{Activity, Item, Runtime, Store, Task};
use coding_crew_core::{ActorKind, Role};
use serde_json::{Value, json};

use crate::envelope::Done;
use crate::error::{Code, Failure, JOURNAL_REMEDY, runtime_remedy, task_remedy, unreadable_remedy};
use crate::identity::ENV_PROJECT;
use crate::write::Call;

/// A located project: its root, its `coding-crew/` folder and its store.
pub struct Project {
    pub root: PathBuf,
    pub data: PathBuf,
    pub store: Store,
}

/// The project root from `--project` or `TALITA_PROJECT`, if given, as the
/// path it was given, bytes and all: a path that is not UTF-8 still names a
/// project (A-F10). The flag beats the env; an empty value is unset. The env
/// is read with `var_os`, since `var` yields `None` for bytes that are not
/// UTF-8 and that would drop the project it names.
pub fn given_root(flag: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = flag.filter(|path| !path.as_os_str().is_empty()) {
        return Some(path.to_path_buf());
    }
    std::env::var_os(ENV_PROJECT)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Find the project: the given root, which must hold `coding-crew/`, or the
/// nearest parent of the current directory that does (ADR 0010).
pub fn locate(flag: Option<&Path>) -> Result<Project, Failure> {
    let data = match given_root(flag) {
        Some(root) => {
            let data = root.join(DATA_DIR);
            if !data.is_dir() {
                return Err(missing(&root));
            }
            data
        }
        None => {
            let cwd = std::env::current_dir().map_err(Failure::internal)?;
            let store = Store::discover(&cwd).map_err(Failure::from)?;
            store
                .root()
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| Failure::internal("the work folder has no parent"))?
        }
    };
    let root = data.parent().map(Path::to_path_buf).unwrap_or_default();
    Ok(Project {
        store: Store::new(data.join(WORK_DIR)),
        root,
        data,
    })
}

/// `project.not_found` for a root that holds no `coding-crew/`. When a project
/// encloses the root, the remedy names it, so a caller does not make a nested
/// one (ADR 0010); otherwise it is the init that makes one here.
fn missing(root: &Path) -> Failure {
    let failure = Failure::new(
        Code::ProjectNotFound,
        format!("{} holds no {DATA_DIR} folder", root.display()),
    );
    match enclosing(root) {
        Some(outer) => failure.remedy(format!("talita --project {} project show", outer.display())),
        None => failure.remedy(format!("talita project init --path {}", root.display())),
    }
}

/// The root of the nearest project above `root`, if one encloses it.
fn enclosing(root: &Path) -> Option<PathBuf> {
    let store = Store::discover(root.parent()?).ok()?;
    store.root().parent()?.parent().map(Path::to_path_buf)
}

/// The file `init` writes in `coding-crew/` to keep the lock out of git.
const GITIGNORE: &str = ".gitignore";

/// `project init`: creates `<dir>/coding-crew/work/` and `coding-crew/.gitignore`
/// listing the lock file. The directory is `--path`, else
/// `--project`/`TALITA_PROJECT`, else the current directory. It writes no task
/// and no journal, so it needs no identity (ADR 0015).
pub fn init(path: Option<&Path>, project_flag: Option<&Path>) -> Result<Done, Failure> {
    let root = match path
        .map(Path::to_path_buf)
        .or_else(|| given_root(project_flag))
    {
        Some(root) => root,
        None => std::env::current_dir().map_err(Failure::internal)?,
    };
    let data = root.join(DATA_DIR);
    if data.exists() {
        return Err(Failure::new(
            Code::ProjectExists,
            format!("{} already exists", data.display()),
        ));
    }
    let work = data.join(WORK_DIR);
    fs::create_dir_all(&work)
        .map_err(|e| Failure::internal(format!("creating {}: {e}", work.display())))?;
    let mut wrote = vec![format!("{WORK_DIR}/")];
    if ignore_lock(&data)? {
        wrote.push(GITIGNORE.to_string());
    }
    let root = fs::canonicalize(&root).unwrap_or(root);
    Ok(Done {
        data: json!({
            "project": printed(&root),
            "data": printed(&root.join(DATA_DIR)),
        }),
        wrote,
        journal: Vec::new(),
        warnings: Vec::new(),
    })
}

/// Writes `<data>/.gitignore` listing the lock file. An existing file is never
/// overwritten. Returns whether this call wrote it.
fn ignore_lock(data: &Path) -> Result<bool, Failure> {
    let path = data.join(GITIGNORE);
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => {
            file.write_all(format!("{LOCK_FILE}\n").as_bytes())
                .map_err(|e| Failure::internal(format!("writing {}: {e}", path.display())))?;
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(Failure::internal(format!(
            "creating {}: {e}",
            path.display()
        ))),
    }
}

/// `project show`: paths, counts, journal and runtime presence, schema.
pub fn show(project: &Project) -> Result<Done, Failure> {
    let tasks = project.store.list()?;
    let items = project.store.list_items()?;
    let journal = project.store.activity_path();
    let runtime = project.store.runtime_path();
    Ok(Done::data(json!({
        "project": printed(&project.root),
        "data": printed(&project.data),
        "work": printed(project.store.root()),
        "journal": { "path": printed(&journal), "exists": journal.is_file() },
        "runtime": { "path": printed(&runtime), "exists": runtime.is_file() },
        "schema_version": SCHEMA_VERSION,
        "tasks": counts(tasks.iter().map(|t| (word(&t.status), word(&t.kind)))),
        "items": counts(items.iter().map(|i| (word(&i.status), word(&i.kind)))),
    })))
}

/// A path for output. A project root is kept as the path it was given, which
/// may not be UTF-8 (A-F10); `serde_json` refuses such a `Path`, so the two
/// verbs that print their paths print the display string instead (FIND-01).
fn printed(path: &Path) -> String {
    path.display().to_string()
}

/// `project check`: parses every file and reports what is wrong. Writes
/// nothing; a report with findings is still `ok`.
pub fn check(project: &Project) -> Result<Done, Failure> {
    let work = project.store.root();
    let mut unreadable = Vec::new();
    let mut tasks: Vec<Task> = Vec::new();
    let mut files = 0usize;
    if work.is_dir() {
        let mut paths: Vec<PathBuf> = fs::read_dir(work)
            .map_err(Failure::internal)?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        paths.sort();
        for path in paths {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(e) => {
                    unreadable.push(json!({
                        "file": rel(&name),
                        "error": e.to_string(),
                        "remedy": task_remedy(&path),
                    }));
                    continue;
                }
            };
            files += 1;
            let parsed = if name.starts_with("TSK") {
                serde_json::from_str::<Task>(&text).map(|t| tasks.push(t))
            } else if name.starts_with("ITM") {
                serde_json::from_str::<Item>(&text).map(|_| ())
            } else {
                continue;
            };
            if let Err(e) = parsed {
                let error = e.to_string();
                let remedy = unreadable_remedy(&path, &error);
                unreadable.push(json!({
                    "file": rel(&name),
                    "error": error,
                    "remedy": remedy,
                }));
            }
        }
    }
    let journal = project.store.activity_path();
    if journal.is_file() {
        files += 1;
        let error = match Activity::read(&journal) {
            Ok(read) if read.unreadable > 0 => Some(format!(
                "{} event(s) this reader cannot read",
                read.unreadable
            )),
            Ok(_) => None,
            Err(e) => Some(e.to_string()),
        };
        if let Some(error) = error {
            unreadable.push(json!({
                "file": coding_crew_core::store::ACTIVITY_FILE,
                "error": error,
                "remedy": JOURNAL_REMEDY,
            }));
        }
    }
    let runtime = project.store.runtime_path();
    if runtime.is_file() {
        files += 1;
        if let Err(e) = Runtime::read(&runtime) {
            unreadable.push(json!({
                "file": coding_crew_core::store::RUNTIME_FILE,
                "error": e.to_string(),
                "remedy": runtime_remedy(&e.to_string()),
            }));
        }
    }

    let duplicate_ids = project.store.duplicate_ids()?;
    let by_id: BTreeMap<&str, &Task> = tasks.iter().map(|t| (t.id.as_str(), t)).collect();

    let mut family = Vec::new();
    let mut dangling = Vec::new();
    let mut criteria = Vec::new();
    for task in &tasks {
        if let Some(parent) = &task.parent {
            match by_id.get(parent.as_str()) {
                None => family.push(
                    json!({ "task": task.id, "detail": format!("parent {parent} does not exist") }),
                ),
                Some(p) if !p.children.contains(&task.id) => family.push(json!({
                    "task": task.id,
                    "detail": format!("parent {parent} does not list it in children"),
                })),
                Some(_) => {}
            }
        }
        for child in &task.children {
            match by_id.get(child.as_str()) {
                None => family.push(
                    json!({ "task": task.id, "detail": format!("child {child} does not exist") }),
                ),
                Some(c) if c.parent.as_deref() != Some(task.id.as_str()) => family.push(json!({
                    "task": task.id,
                    "detail": format!("child {child} names another parent"),
                })),
                Some(_) => {}
            }
        }
        for on in &task.depends_on {
            if !by_id.contains_key(on.as_str()) {
                dangling.push(json!({ "task": task.id, "on": on }));
            }
        }
        for criterion in &task.acceptance_criteria {
            let derived = criterion.effective_status();
            if criterion.status != derived {
                criteria.push(json!({
                    "task": task.id,
                    "criterion": criterion.id,
                    "stored": word(&criterion.status),
                    "derived": word(&derived),
                }));
            }
        }
    }
    family.sort_by_key(|v| v["task"].as_str().unwrap_or_default().to_string());
    family.dedup();

    let clean = unreadable.is_empty()
        && duplicate_ids.is_empty()
        && family.is_empty()
        && dangling.is_empty()
        && criteria.is_empty();
    Ok(Done::data(json!({
        "clean": clean,
        "files": files,
        "unreadable": unreadable,
        "duplicate_ids": duplicate_ids,
        "family_mismatches": family,
        "dangling_depends_on": dangling,
        "criterion_status_mismatches": criteria,
    })))
}

/// A work file's path relative to `coding-crew/`.
fn rel(name: &str) -> String {
    format!("{WORK_DIR}/{name}")
}

/// The record's word for an enum value.
fn word<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(s)) => s,
        _ => String::new(),
    }
}

/// Totals by status and by kind.
fn counts(pairs: impl Iterator<Item = (String, String)>) -> Value {
    let mut total = 0usize;
    let mut status: BTreeMap<String, usize> = BTreeMap::new();
    let mut kind: BTreeMap<String, usize> = BTreeMap::new();
    for (s, k) in pairs {
        total += 1;
        *status.entry(s).or_default() += 1;
        *kind.entry(k).or_default() += 1;
    }
    json!({ "total": total, "by_status": status, "by_kind": kind })
}

/// `project migrate`: rename the stored role words (`creator` → `planner`,
/// `runner` → `builder`) in the work files, batches and runtime record, under
/// the store lock, and in the flow configuration's `[[order]]` steps. The
/// human's or the orchestrator's. A second run changes nothing.
pub fn migrate(call: &Call, config: Option<&Path>) -> Result<Done, Failure> {
    let actor = &call.actor;
    if actor.kind != ActorKind::Human && actor.role != Some(Role::Orchestrator) {
        return Err(Failure::new(
            Code::RoleWrong,
            "project migrate is the human's or the orchestrator's",
        )
        .remedy("act as --role orchestrator"));
    }
    let lock = call.project.store.lock()?;
    let (files, roles) = lock.migrate_roles()?;
    let config = match config.filter(|path| path.is_file()) {
        None => Value::Null,
        Some(path) => {
            let text = fs::read_to_string(path)
                .map_err(|e| Failure::internal(format!("reading {}: {e}", path.display())))?;
            let (migrated, count) = config::migrate_roles(&text)
                .map_err(|e| Failure::new(Code::InputInvalid, e.to_string()))?;
            if count > 0 {
                Config::write_text(path, &migrated)
                    .map_err(|e| Failure::internal(e.to_string()))?;
            }
            json!({ "file": path.display().to_string(), "roles": count })
        }
    };
    drop(lock);
    let data_dir = call
        .project
        .store
        .root()
        .parent()
        .unwrap_or(call.project.store.root());
    let wrote = files
        .iter()
        .map(|path| {
            path.strip_prefix(data_dir)
                .unwrap_or(path)
                .display()
                .to_string()
        })
        .collect();
    Ok(Done {
        data: json!({
            "migrated": { "files": files.len(), "roles": roles },
            "config": config,
        }),
        wrote,
        ..Done::default()
    })
}
