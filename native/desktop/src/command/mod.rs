//! Everything the application does is a command with a lasting name. The
//! command line, an assistant and other programs use the same list and the
//! same way in, in the open window or without one.

mod engine;
mod list;
mod session;

pub(crate) use engine::Ask;

use std::ffi::OsStr;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use openaec_command::cli::Tool;
pub use openaec_command::link::{Choice, Settings, WhenClosed};
use openaec_command::link::{Request, Server};
use openaec_command::{Folders, Front, Host};
use session::Session;

/// The name of the application in the list of the launcher and before its
/// tools for an assistant.
pub const APP: &str = "pointcloud";
const PROGRAM: &str = "pointcloud-cli";

fn headless(folders: Folders, file: Option<&str>) -> Result<Box<dyn Host>, String> {
    let asks = engine::start()?;
    let mut session = Session::new(Box::new(move |ask| asks.send(ask).is_ok()), false, folders);
    if let Some(file) = file {
        session.open_named(file)?;
    }
    Ok(Box::new(session))
}

/// The arguments of the command line, when this program was started as that:
/// under its name, or with `--cli` in front, as the shared code starts it.
pub fn asked(program: Option<&OsStr>, first: Option<&OsStr>) -> bool {
    let named = program
        .and_then(|program| Path::new(program).file_stem())
        .is_some_and(|name| name.eq_ignore_ascii_case(PROGRAM));
    named || first.is_some_and(|first| first == "--cli" || first == "mcp")
}

fn tool() -> Tool {
    Tool {
        app: APP,
        name: "Open Pointcloud Studio",
        version: env!("CARGO_PKG_VERSION"),
        commands: list::commands().to_vec(),
        headless,
        program: &["open-pointcloud-studio"],
    }
}

/// What an assistant runs to connect itself to this application.
pub fn connect_line() -> String {
    let (program, args) = openaec_command::cli::registration(&tool());
    openaec_command::cli::registration_texts(&format!("openaec-{APP}"), &program, &args).0
}

/// What the person chose about assistants, or the launcher when it decides.
/// Tests keep off the settings of whoever runs them.
pub fn access() -> Choice {
    match openaec_command::settings_dir(APP) {
        Some(dir) if !cfg!(test) => Choice::now(&dir),
        _ => Choice::default(),
    }
}

/// Keep the choice of the person. The one of the launcher is only its own.
pub fn keep_access(settings: &Settings) -> Result<(), String> {
    match openaec_command::settings_dir(APP) {
        Some(dir) if !cfg!(test) && !Choice::now(&dir).launcher => settings.save(&dir),
        _ => Ok(()),
    }
}

/// Be the command line; the answer is the exit status.
pub fn main(args: impl IntoIterator<Item = String>) -> i32 {
    let tool = tool();
    let status = openaec_command::cli::main(&tool, args);
    #[cfg(not(test))]
    crate::camera_views::leave_own_directory();
    status
}

/// The way into the open window for the command line and for assistants.
pub struct Window {
    server: Arc<Mutex<Option<Server>>>,
    told: Option<std::path::PathBuf>,
}

impl Window {
    /// Let them in. What they ask goes out through `asks`, to be answered by
    /// the window.
    pub fn open(asks: tokio::sync::mpsc::UnboundedSender<Ask>) -> Option<Self> {
        let dir = openaec_command::settings_dir(APP)?;
        let folders = Choice::now(&dir).settings.folders();
        let way = Box::new(move |ask| asks.send(ask).is_ok());
        let session = Mutex::new(Session::new(way, true, folders));
        let server: Arc<Mutex<Option<Server>>> = Arc::default();
        let (link, settings) = (Arc::downgrade(&server), dir.clone());
        let carry_out = move |request: Request| {
            let mut session = session.lock().unwrap_or_else(PoisonError::into_inner);
            session.allow(Choice::now(&settings).settings.folders());
            let answer = session.execute(&request.command, &request.params);
            let front = session.front();
            if let Some(link) = link.upgrade() {
                let link = link.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(server) = &*link {
                    let _ = server.front(&front);
                }
            }
            request.answer(answer);
        };
        match Server::start(&dir, env!("CARGO_PKG_VERSION"), carry_out) {
            Ok(open) => {
                *server.lock().unwrap_or_else(PoisonError::into_inner) = Some(open);
                Some(Self { server, told: None })
            }
            Err(error) => {
                eprintln!("Commands from outside are unavailable: {error}");
                None
            }
        }
    }

    /// Say which project is open, so that an assistant goes on in it when
    /// the window closes.
    pub fn tell(&mut self, path: Option<&Path>) {
        if self.told.as_deref() == path {
            return;
        }
        self.told = path.map(Path::to_path_buf);
        let front = Front {
            path: self.told.clone(),
            chosen: true,
            ..Front::default()
        };
        let server = self.server.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(server) = &*server {
            let _ = server.front(&front);
        }
    }
}

#[cfg(test)]
mod tests;
