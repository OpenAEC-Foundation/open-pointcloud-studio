//! One document that the command line, an assistant and other programs work
//! in, in the open window or without one. It carries out the commands every
//! OpenAEC tool has, keeps an assistant inside the folders the person chose,
//! and hands everything else to the tools of the application.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use openaec_command::{check, find, link, Folders, Front, Host};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::engine::Ask;
use super::list::{commands, entry, writes, Touch};
use super::APP;
use crate::ifcx_project::ProjectState;
use crate::mcp::{call_tool_with, CommandLink};

/// How long one command may take.
const PATIENCE: Duration = Duration::from_secs(3600);
/// How long the window gets to answer what it answers at once.
const ANSWER: Duration = Duration::from_secs(60);
const PROJECT: &str = "ifcx";
/// The changes that can be taken back.
const UNDO: usize = 100;

pub type Way = Box<dyn Fn(Ask) -> bool + Send + Sync>;

pub struct Session {
    way: Way,
    /// It works in the open window.
    window: bool,
    folders: Folders,
    /// Files the person named: they may be saved wherever they are.
    given: Vec<PathBuf>,
    undo: Vec<Before>,
    redo: Vec<After>,
    /// What was done since the project was opened, to do it again after a
    /// crash or in the window.
    done: Vec<Done>,
    /// How much of that the file on disk holds; `None` when it holds what
    /// was taken back and followed by something else.
    saved: Option<usize>,
}

/// A command that was carried out. Its answer names what it made.
#[derive(Clone, Serialize, Deserialize)]
struct Done {
    id: String,
    params: Value,
    answer: Value,
}

/// The project before a change, and how much was done then.
struct Before {
    state: ProjectState,
    done: usize,
}

/// The project before a change was taken back, and what was done since.
struct After {
    state: ProjectState,
    done: Vec<Done>,
}

struct Tools<'a>(&'a Way);

impl CommandLink for Tools<'_> {
    fn exec(&mut self, command: &Value) -> Result<Value, String> {
        asked(self.0, |reply| Ask::Api(command.clone(), reply), ANSWER)
    }
}

fn asked<T>(
    way: &Way,
    ask: impl FnOnce(Sender<T>) -> Ask,
    patience: Duration,
) -> Result<T, String> {
    let (reply, answer) = mpsc::channel();
    if !way(ask(reply)) {
        return Err("the application has closed".into());
    }
    answer
        .recv_timeout(patience)
        .map_err(|_| "the application gave no answer".into())
}

fn same_file(one: &Path, other: &Path) -> bool {
    one == other
        || matches!((one.canonicalize(), other.canonicalize()), (Ok(one), Ok(other)) if one == other)
}

impl Session {
    pub fn new(way: Way, window: bool, folders: Folders) -> Self {
        Self {
            way,
            window,
            folders,
            given: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            done: Vec::new(),
            saved: Some(0),
        }
    }

    /// Open a file the person named, which may be anywhere.
    pub fn open_named(&mut self, file: &str) -> Result<(), String> {
        let folders = std::mem::replace(&mut self.folders, Folders::everywhere());
        let opened = self.open(file);
        self.folders = folders;
        opened?;
        self.given.extend(self.path());
        self.allow(self.folders.clone());
        Ok(())
    }

    fn ask<T>(&self, ask: impl FnOnce(Sender<T>) -> Ask) -> Result<T, String> {
        asked(&self.way, ask, ANSWER)
    }

    fn state(&self) -> (Option<PathBuf>, bool) {
        self.ask(Ask::Front).unwrap_or_default()
    }

    fn path(&self) -> Option<PathBuf> {
        self.state().0
    }

    /// Wait until the application is done with what it is at.
    fn settle(&self) -> Result<(), String> {
        if self.window {
            let mut link = Tools(&self.way);
            let limit = json!({"timeout_seconds": PATIENCE.as_secs()});
            return call_tool_with("wait_until_idle", &limit, &mut link).map(|_| ());
        }
        asked(&self.way, Ask::Idle, PATIENCE)
    }

    fn may_drop(&self, params: &Value) -> Result<(), String> {
        if params["discard"] != true && self.state().1 {
            return Err(
                "The project has unsaved changes. Save it first, or pass discard: true.".into(),
            );
        }
        Ok(())
    }

    fn fresh(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.done.clear();
        self.saved = Some(0);
    }

    fn create(&mut self) -> Result<Value, String> {
        self.ask(Ask::New)?;
        self.settle()?;
        self.fresh();
        Ok(Value::Null)
    }

    fn open(&mut self, path: &str) -> Result<Value, String> {
        let path = self.folders.reading(path)?;
        if !path
            .extension()
            .is_some_and(|kind| kind.eq_ignore_ascii_case(PROJECT))
        {
            return Err(format!(
                "{}: a project is an .ifcx file. scan.open adds a point cloud.",
                path.display()
            ));
        }
        let before = self.ask(|reply| Ask::Moment(true, reply))?;
        self.ask(Ask::New)?;
        self.settle()?;
        let opened = self
            .tool("open", json!({"path": path}))
            .and_then(|_| self.settle())
            .and_then(|()| match self.path() {
                Some(own) if same_file(&own, &path) => Ok(()),
                _ => Err(self.said()),
            });
        if let Err(error) = opened {
            if let Ok(before) = before {
                self.ask(|reply| Ask::PutBack(before, reply))?;
                self.settle()?;
            }
            return Err(format!("{}: {error}", path.display()));
        }
        self.fresh();
        Ok(json!({"path": path}))
    }

    /// What the status bar says: why something did not happen.
    fn said(&self) -> String {
        self.tool("status", json!({}))
            .ok()
            .and_then(|answer| answer["result"]["status"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "it could not be opened".into())
    }

    fn save(&mut self, params: &Value) -> Result<Value, String> {
        let overwrite = params["overwrite"] == true;
        let own = self.path();
        let mine = |session: &Self, path: &Path| {
            session.window || session.given.iter().any(|given| same_file(given, path))
        };
        let path = match (params["path"].as_str(), own.as_deref()) {
            (None, None) => {
                return Err("path is needed: this project has no file yet.".into());
            }
            (named, Some(own)) if named.is_none_or(|path| same_file(Path::new(path), own)) => {
                if mine(self, own) {
                    own.to_path_buf()
                } else {
                    self.folders
                        .writing(&own.display().to_string(), PROJECT, true)?
                }
            }
            (named, _) => {
                let mut path = PathBuf::from(named.unwrap_or_default());
                if path.extension().is_none() {
                    path.set_extension(PROJECT);
                }
                self.folders
                    .writing(&path.display().to_string(), PROJECT, overwrite)?
            }
        };
        if !self.window {
            link::free(APP, &path)?;
        }
        // The application writes over no other file. One that is to be
        // replaced stands aside until the new one is there.
        let aside = (path.exists() && !own.is_some_and(|own| same_file(&own, &path)))
            .then(|| path.with_extension("ifcx-before"));
        if let Some(aside) = &aside {
            std::fs::rename(&path, aside)
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        let saved = self.tool(
            "save_project",
            json!({"path": path, "wait_seconds": PATIENCE.as_secs()}),
        );
        if let Some(aside) = &aside {
            let _ = match &saved {
                Ok(_) => std::fs::remove_file(aside),
                Err(_) => std::fs::rename(aside, &path),
            };
        }
        let saved = saved?;
        self.settle()?;
        self.saved = Some(self.done.len());
        let mut answer = json!({"path": path});
        if saved["job"]["notes"]
            .as_array()
            .is_some_and(|notes| !notes.is_empty())
        {
            answer["notes"] = saved["job"]["notes"].clone();
        }
        Ok(answer)
    }

    /// Carry out a tool of the application and give its answer.
    fn tool(&self, name: &str, params: Value) -> Result<Value, String> {
        let answer = call_tool_with(name, &params, &mut Tools(&self.way))?;
        if answer["ok"] == false {
            return Err(answer["error"]
                .as_str()
                .unwrap_or("it did not work")
                .to_owned());
        }
        if answer["job"]["state"] == "failed" {
            return Err(answer["job"]["error"]
                .as_str()
                .unwrap_or("it did not work")
                .to_owned());
        }
        Ok(answer)
    }

    fn take_back(&mut self, again: bool) -> Result<Value, String> {
        if self.window {
            // The person sees it happen, and the buttons do the same.
            return self
                .tool(if again { "redo_delete" } else { "undo_delete" }, json!({}))
                .map(plain);
        }
        let nothing = if again {
            "There is nothing to do again."
        } else {
            "There is nothing to take back."
        };
        if (again && self.redo.is_empty()) || (!again && self.undo.is_empty()) {
            return Err(nothing.into());
        }
        let now = self.ask(|reply| Ask::Moment(false, reply))??;
        if again {
            let after = self.redo.pop().ok_or(nothing)?;
            self.put_back(after.state)?;
            self.undo.push(Before {
                state: now,
                done: self.done.len(),
            });
            self.done.extend(after.done);
        } else {
            let before = self.undo.pop().ok_or(nothing)?;
            self.put_back(before.state)?;
            let done = self.done.split_off(before.done.min(self.done.len()));
            self.redo.push(After { state: now, done });
        }
        Ok(Value::Null)
    }

    fn put_back(&self, state: ProjectState) -> Result<(), String> {
        self.ask(|reply| Ask::PutBack(state, reply))?;
        self.settle()
    }

    /// What was done since the file was saved; `None` when that does not tell
    /// what the project is now.
    fn unsaved_work(&self) -> Option<&[Done]> {
        self.done.get(self.saved?..)
    }

    /// A folder inside those the person chose. The shared rules are about
    /// files, so they are asked about one in it.
    fn folder(&self, path: &str, write: bool) -> Result<PathBuf, String> {
        let inside = Path::new(path).join("file.any");
        let inside = inside.display().to_string();
        let written = self.folders.writing(&inside, "any", false);
        let allowed = if write || written.is_ok() {
            written
        } else {
            let read = self.folders.read.clone();
            Folders::new(Vec::new(), read)
                .writing(&inside, "any", false)
                .map_err(|_| format!("{path}: outside the folders an assistant may open from."))
        }?;
        Ok(allowed.parent().map(Path::to_path_buf).unwrap_or(allowed))
    }

    /// The parameters for the tool, with every file inside the folders.
    fn within(&self, id: &str, touch: Touch, params: &Value) -> Result<Map<String, Value>, String> {
        let mut params = params.as_object().cloned().unwrap_or_default();
        let overwrite = params.remove("overwrite") == Some(json!(true));
        for name in ["path", "folder", "directory"] {
            let Some(path) = params.get(name).and_then(Value::as_str) else {
                continue;
            };
            let kind = |path: &Path| {
                let kind = path.extension().and_then(|kind| kind.to_str());
                kind.unwrap_or_default().to_owned()
            };
            let allowed = if name != "path" {
                self.folder(path, true)?
            } else if writes(id, touch) {
                // Never over the project or a scan that is open.
                let open = self.path().into_iter().chain(self.sources());
                let reach = self.folders.except(open);
                let allowed = reach.writing(path, &kind(Path::new(path)), overwrite)?;
                if id == "registration.export" {
                    let beside = allowed.with_extension("registration.json");
                    reach.writing(&beside.display().to_string(), "json", overwrite)?;
                }
                allowed
            } else if Path::new(path).is_dir() {
                self.folder(path, false)?
            } else {
                self.folders.reading(path)?
            };
            params.insert(name.into(), json!(allowed));
        }
        Ok(params)
    }

    /// The files of the open scans.
    fn sources(&self) -> Vec<PathBuf> {
        let status = self.tool("status", json!({})).unwrap_or_default();
        let clouds = status["result"]["clouds"].as_array();
        clouds
            .into_iter()
            .flatten()
            .filter_map(|cloud| cloud["path"].as_str().map(PathBuf::from))
            .collect()
    }

    fn own_command(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        let (tool, touch) = entry(id).ok_or_else(|| format!("Unknown command {id}."))?;
        if id == "scan.open"
            && params["path"].as_str().is_some_and(|path| {
                Path::new(path)
                    .extension()
                    .is_some_and(|kind| kind.eq_ignore_ascii_case(PROJECT))
            })
        {
            return Err("scan.open adds a point cloud; file.open opens a project.".into());
        }
        let mut within = self.within(id, touch, params)?;
        let waits = crate::mcp::find_tool(tool)
            .is_some_and(|tool| !tool.schema["properties"]["wait_seconds"].is_null());
        if waits {
            within.insert("wait_seconds".into(), json!(PATIENCE.as_secs()));
        }
        if touch == Touch::Reads || (self.window && touch == Touch::Screen) {
            let answer = self.tool(tool, within.into())?;
            if id == "scan.buildIndex" {
                self.settle()?;
            }
            return Ok(plain(answer));
        }
        let before = match touch {
            Touch::Changes | Touch::Both => self.ask(|reply| Ask::Moment(false, reply))?.ok(),
            _ => None,
        };
        let count = |session: &Self| session.scans();
        let scans = count(self);
        let mut answer = self
            .tool(tool, within.into())
            .and_then(|answer| self.settle().map(|()| answer));
        if id == "scan.open" && answer.is_ok() && count(self) == scans {
            answer = Err(self.said());
        }
        if touch.changes() {
            let after = self.ask(|reply| Ask::Moment(false, reply))?.ok();
            let changed = match (&before, &after) {
                (Some(before), Some(after)) => !before.same(after),
                _ => true,
            };
            match (&answer, before) {
                // A command that fails changes nothing.
                (Err(_), Some(before)) if changed && !self.window => {
                    self.ask(|reply| Ask::PutBack(before, reply))?;
                    self.settle()?;
                }
                (Ok(answer), Some(before)) => {
                    // What the file holds was taken back, and now it differs.
                    if self.saved.is_some_and(|saved| self.done.len() < saved) {
                        self.saved = None;
                    }
                    if changed {
                        self.undo.push(Before {
                            state: before,
                            done: self.done.len(),
                        });
                        self.redo.clear();
                        if self.undo.len() > UNDO {
                            self.undo.remove(0);
                        }
                    }
                    self.done.push(Done {
                        id: id.to_owned(),
                        params: params.clone(),
                        answer: answer.clone(),
                    });
                }
                _ => {}
            }
        }
        answer.map(plain)
    }

    fn scans(&self) -> usize {
        self.tool("status", json!({}))
            .ok()
            .and_then(|answer| answer["result"]["clouds"].as_array().map(Vec::len))
            .unwrap_or(0)
    }

    fn inspect(&self) -> Result<Value, String> {
        let status = self.tool("status", json!({}))?;
        let (path, unsaved) = self.state();
        let status = &status["result"];
        let mut seen = json!({
            "path": path,
            "unsaved": unsaved,
            "files": path.iter().collect::<Vec<_>>(),
            "scans": status["clouds"],
            "active": status["active"],
            "section": status["section"],
            "measurement": status["measure"],
        });
        for (name, tool, field) in [
            ("views", "list_camera_views", "views"),
            ("drawings", "list_drawings", "drawings"),
            ("sheets", "list_sheets", "sheets"),
        ] {
            if let Ok(answer) = self.tool(tool, json!({})) {
                seen[name] = answer[field].clone();
            }
        }
        Ok(seen)
    }

    /// Go on with the document of another session.
    fn go_on(&mut self, kept: &Value) -> Result<Value, String> {
        if !kept.is_object() {
            return Err("This project cannot be handed over.".into());
        }
        let path = kept["path"].as_str();
        let (own, unsaved) = self.state();
        let work = kept["unsaved"] == true;
        if let (Some(path), Some(own)) = (path, &own) {
            if same_file(Path::new(path), own) && !work {
                return Ok(Value::Null);
            }
        }
        if unsaved {
            return Err("There are other changes in the open project.".into());
        }
        let done: Vec<Done> = match (&kept["done"], work) {
            (Value::Array(_), _) => {
                serde_json::from_value(kept["done"].clone()).map_err(|error| error.to_string())?
            }
            (_, true) => return Err("These changes cannot be done again.".into()),
            _ => Vec::new(),
        };
        let before = self.ask(|reply| Ask::Moment(true, reply))?.ok();
        // It was allowed there, and the person's own work moves along.
        let folders = std::mem::replace(&mut self.folders, Folders::everywhere());
        let went = self.again(path, done);
        self.folders = folders;
        if let Err(error) = went {
            // Half of it would stand in the way of trying again.
            self.create()?;
            if let Some(before) = before {
                self.put_back(before)?;
            }
            return Err(error);
        }
        if kept["chosen"] == true {
            self.given.extend(path.map(PathBuf::from));
            self.allow(self.folders.clone());
        }
        Ok(Value::Null)
    }

    /// Open the file and do again what was done.
    fn again(&mut self, path: Option<&str>, done: Vec<Done>) -> Result<(), String> {
        match path {
            Some(path) => self.open(path)?,
            None => self.create()?,
        };
        let mut names = HashMap::new();
        for Done { id, params, answer } in done {
            let mut params = renamed(params, &names);
            let (_, touch) = entry(&id).ok_or_else(|| format!("Unknown command {id}."))?;
            if writes(&id, touch) && params["path"].is_string() {
                // It is there already: this wrote it the first time.
                params["overwrite"] = json!(true);
            }
            let made = self
                .own_command(&id, &params)
                .map_err(|error| format!("{id}: {error}"))?;
            pair(&answer, &made, &mut names);
        }
        Ok(())
    }
}

/// What was made again has another identifier: find the old and the new one
/// at the same place of the two answers.
fn pair(old: &Value, new: &Value, names: &mut HashMap<String, String>) {
    match (old, new) {
        (Value::String(old), Value::String(new)) => {
            let identifier = |text: &str| uuid::Uuid::parse_str(text).is_ok();
            if old != new && identifier(old) && identifier(new) {
                names.insert(old.clone(), new.clone());
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            for (old, new) in old.iter().zip(new) {
                pair(old, new, names);
            }
        }
        (Value::Object(old), Value::Object(new)) => {
            for (name, old) in old {
                if let Some(new) = new.get(name) {
                    pair(old, new, names);
                }
            }
        }
        _ => {}
    }
}

fn renamed(value: Value, names: &HashMap<String, String>) -> Value {
    match value {
        Value::String(text) => Value::String(names.get(&text).cloned().unwrap_or(text)),
        Value::Array(list) => list
            .into_iter()
            .map(|value| renamed(value, names))
            .collect(),
        Value::Object(fields) => fields
            .into_iter()
            .map(|(name, value)| (name, renamed(value, names)))
            .collect::<Map<_, _>>()
            .into(),
        other => other,
    }
}

/// An answer without the mark that it worked.
fn plain(mut answer: Value) -> Value {
    if let Some(fields) = answer.as_object_mut() {
        fields.remove("ok");
        if fields.get("timed_out") == Some(&Value::Bool(false)) {
            fields.remove("timed_out");
        }
        if fields.is_empty() {
            return Value::Null;
        }
    }
    answer
}

impl Host for Session {
    fn execute(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        if id == link::CONTINUE {
            return self.go_on(params);
        }
        let command = find(commands(), id)?;
        check(command, params)?;
        if command.needs_app && !self.window {
            return Err(format!(
                "{id} works on the screen, so it needs the open app. This session has no window."
            ));
        }
        match id {
            "document.inspect" => self.inspect(),
            "document.preview" => self
                .ask(Ask::Preview)
                .map(|image| json!({"kind": "svg", "svg": image})),
            "file.new" => {
                self.may_drop(params)?;
                self.create()
            }
            "file.open" => {
                self.may_drop(params)?;
                self.open(params["path"].as_str().unwrap_or_default())
            }
            "file.save" => self.save(params),
            "edit.undo" => self.take_back(false),
            "edit.redo" => self.take_back(true),
            "points.delete" => self.tool("delete_selection", json!({})).map(plain),
            "app.folders" => Ok(json!({"read": self.folders.read, "write": self.folders.write})),
            "app.screenshot" => {
                let mut shot =
                    Tools(&self.way).exec(&json!({"command": "screenshot", "base64": true}))?;
                let data = shot["png_base64"].take();
                if !data.is_string() {
                    return Err(shot["error"]
                        .as_str()
                        .unwrap_or("there is no picture")
                        .into());
                }
                Ok(json!({
                    "image": {"data": data, "mediaType": "image/png"},
                    "width": shot["width"],
                    "height": shot["height"],
                }))
            }
            _ => self.own_command(id, params),
        }
    }

    fn front(&self) -> Front {
        let (path, unsaved) = self.state();
        Front {
            chosen: path.as_ref().is_some_and(|path| {
                self.window || self.given.iter().any(|given| same_file(given, path))
            }),
            path,
            unsaved,
            ..Front::default()
        }
    }

    fn kept(&self) -> Vec<Value> {
        let front = self.front();
        if front.path.is_none() && !front.unsaved {
            return Vec::new();
        }
        vec![json!({
            "path": front.path,
            "chosen": front.chosen,
            "unsaved": front.unsaved,
            "done": self.unsaved_work(),
        })]
    }

    fn gave(&mut self, taken: &[bool]) {
        if taken.first() == Some(&true) {
            let _ = self.create();
        }
    }

    fn save_all(&mut self) {
        if matches!(self.state(), (Some(_), true)) {
            let _ = self.save(&json!({}));
        }
    }

    fn allow(&mut self, folders: Folders) {
        self.folders = folders.naming(self.given.clone());
    }
}
