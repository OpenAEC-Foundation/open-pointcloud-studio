//! One document that the command line, an assistant and other programs work
//! in, in the open window or without one. It carries out the commands every
//! OpenAEC tool has, keeps an assistant inside the folders the person chose,
//! and hands everything else to the tools of the application.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use openaec_command::{check, find, link, Folders, Front, Host};
use serde_json::{json, Map, Value};

use super::engine::Ask;
use super::list::{commands, entry, Touch};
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
    undo: Vec<ProjectState>,
    redo: Vec<ProjectState>,
    /// The changes since the file was opened or saved, to do them again after
    /// a crash or in the window; `None` when they no longer tell it all.
    done: Option<Vec<(String, Value)>>,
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
            done: Some(Vec::new()),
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
        self.done = Some(Vec::new());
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
        self.done = Some(Vec::new());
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
        let to = if again {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        let to = to.ok_or(if again {
            "There is nothing to do again."
        } else {
            "There is nothing to take back."
        })?;
        let now = self.ask(|reply| Ask::Moment(false, reply))??;
        self.ask(|reply| Ask::PutBack(to, reply))?;
        self.settle()?;
        if again {
            self.undo.push(now);
            self.done = None;
        } else {
            self.redo.push(now);
            // Past the moment of opening or saving the changes tell nothing.
            if let Some(done) = &mut self.done {
                if done.pop().is_none() {
                    self.done = None;
                }
            }
        }
        Ok(Value::Null)
    }

    /// The parameters for the tool, with every file inside the folders.
    fn within(&self, touch: Touch, params: &Value) -> Result<Map<String, Value>, String> {
        let mut params = params.as_object().cloned().unwrap_or_default();
        let overwrite = params.remove("overwrite") == Some(json!(true));
        for name in ["path", "folder", "directory"] {
            let Some(path) = params.get(name).and_then(Value::as_str) else {
                continue;
            };
            let kind = Path::new(path)
                .extension()
                .and_then(|kind| kind.to_str())
                .unwrap_or_default()
                .to_owned();
            let reach = match self.path() {
                Some(own) => self.folders.except([own]),
                None => self.folders.clone(),
            };
            let allowed = if touch == Touch::Writes {
                reach.writing(path, &kind, overwrite)?
            } else {
                reach.reading(path)?
            };
            params.insert(name.into(), json!(allowed));
        }
        Ok(params)
    }

    fn own_command(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        let (tool, touch) = entry(id).ok_or_else(|| format!("Unknown command {id}."))?;
        let mut within = self.within(touch, params)?;
        let waits = crate::mcp::find_tool(tool)
            .is_some_and(|tool| !tool.schema["properties"]["wait_seconds"].is_null());
        if waits {
            within.insert("wait_seconds".into(), json!(PATIENCE.as_secs()));
        }
        if touch == Touch::Reads || (self.window && touch == Touch::Screen) {
            return self.tool(tool, within.into()).map(plain);
        }
        let before = match touch {
            Touch::Changes => self.ask(|reply| Ask::Moment(false, reply))?.ok(),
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
        if touch == Touch::Changes {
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
                (Ok(_), Some(before)) => {
                    if changed {
                        self.undo.push(before);
                        self.redo.clear();
                        if self.undo.len() > UNDO {
                            self.undo.remove(0);
                        }
                    }
                    if let Some(done) = &mut self.done {
                        done.push((id.to_owned(), params.clone()));
                    }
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
        let done: Vec<(String, Value)> = match (&kept["done"], work) {
            (Value::Array(_), _) => {
                serde_json::from_value(kept["done"].clone()).map_err(|error| error.to_string())?
            }
            (_, true) => return Err("These changes cannot be done again.".into()),
            _ => Vec::new(),
        };
        // It was allowed there, and the person's own work moves along.
        let folders = std::mem::replace(&mut self.folders, Folders::everywhere());
        let went = (|| {
            match path {
                Some(path) => self.open(path)?,
                None => self.create()?,
            };
            for (id, params) in &done {
                self.own_command(id, params)
                    .map_err(|error| format!("{id}: {error}"))?;
            }
            Ok(Value::Null)
        })();
        self.folders = folders;
        if kept["chosen"] == true {
            self.given.extend(path.map(PathBuf::from));
            self.allow(self.folders.clone());
        }
        went
    }
}

/// An answer without the mark that it worked.
fn plain(mut answer: Value) -> Value {
    if let Some(fields) = answer.as_object_mut() {
        fields.remove("ok");
        fields.remove("timed_out");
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
        if front.unsaved && self.done.is_none() {
            return vec![Value::Null];
        }
        vec![json!({
            "path": front.path,
            "chosen": front.chosen,
            "unsaved": front.unsaved,
            "done": self.done,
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
