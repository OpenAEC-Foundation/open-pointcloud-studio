//! The application without a window: the same `Studio` that draws the window
//! takes the same messages, on a thread of its own. Work it starts in the
//! background comes back as messages, as in the window.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use iced::Task;
use iced_runtime::futures::futures::StreamExt;
use iced_runtime::Action;
use serde_json::{json, Value};

use crate::ifcx_project::ProjectState;
use crate::native_api::ApiCommand;
use crate::{Message, Studio};

/// What the session asks of the application, with or without a window.
#[derive(Debug, Clone)]
pub enum Ask {
    /// A command of the local API, answered as the API does.
    Api(Value, Sender<Value>),
    /// The file of the open project, and whether it has unsaved changes.
    Front(Sender<(Option<PathBuf>, bool)>),
    /// An empty project.
    New(Sender<()>),
    /// The project as it is, to put back later.
    /// With true also with the file it is in.
    Moment(bool, Sender<Result<ProjectState, String>>),
    PutBack(ProjectState, Sender<()>),
    /// The open scans from above, as an SVG image.
    Preview(Sender<String>),
    /// Answered once no work is under way.
    Idle(Sender<()>),
}

enum Event {
    Message(Box<Message>),
    Ended,
    Ask(Ask),
    Stop,
}

/// How soon the application is looked at again while somebody waits.
const LOOK: Duration = Duration::from_millis(15);
/// How often the clock of the window ticks.
const CLOCK: Duration = Duration::from_secs(2);

/// Start the application without a window; what is asked goes in through the
/// answer. It ends when that is dropped.
pub fn start() -> Result<Sender<Ask>, String> {
    let (asks, asked) = mpsc::channel::<Ask>();
    let (events, happened) = mpsc::channel::<Event>();
    let forward = events.clone();
    #[cfg(not(test))]
    crate::camera_views::use_own_directory().map_err(|error| error.to_string())?;
    #[cfg(test)]
    let settings = crate::camera_views::directory();
    thread::spawn(move || {
        for ask in asked {
            if forward.send(Event::Ask(ask)).is_err() {
                return;
            }
        }
        // Nobody asks anything any more.
        let _ = forward.send(Event::Stop);
    });
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    thread::Builder::new()
        .name("studio".into())
        // The window has the main thread, with the stack of that.
        .stack_size(16 << 20)
        .spawn(move || {
            #[cfg(test)]
            if let Some(settings) = settings {
                crate::camera_views::use_test_directory(&settings);
            }
            run(&runtime, &events, &happened);
        })
        .map_err(|error| error.to_string())?;
    Ok(asks)
}

fn run(runtime: &tokio::runtime::Runtime, events: &Sender<Event>, happened: &Receiver<Event>) {
    let mut studio = Studio::without_window();
    let mut running = 0usize;
    let mut waiting: Vec<Sender<()>> = Vec::new();
    let mut clock = Instant::now();
    loop {
        let event = match happened.recv_timeout(if waiting.is_empty() { CLOCK } else { LOOK }) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let quiet = event.is_none();
        match event {
            Some(Event::Message(message)) => {
                let task = studio.update(*message);
                running += spawn(runtime, events, task);
            }
            Some(Event::Stop) => return,
            Some(Event::Ended) => running -= 1,
            Some(Event::Ask(Ask::Idle(answer))) => waiting.push(answer),
            Some(Event::Ask(ask)) => {
                let task = studio.update(Message::Command(ask));
                running += spawn(runtime, events, task);
            }
            None => {}
        }
        if clock.elapsed() >= CLOCK {
            clock = Instant::now();
            let task = studio.update(Message::MemoryTick);
            running += spawn(runtime, events, task);
        }
        if quiet && running == 0 && !waiting.is_empty() && !studio.at_work() {
            for answer in waiting.drain(..) {
                let _ = answer.send(());
            }
        }
    }
}

/// Carry out what a message asks for. Only its messages count: there is no
/// window to act on.
fn spawn(runtime: &tokio::runtime::Runtime, events: &Sender<Event>, task: Task<Message>) -> usize {
    let Some(mut stream) = iced_runtime::task::into_stream(task) else {
        return 0;
    };
    let events = events.clone();
    runtime.spawn(async move {
        while let Some(action) = stream.next().await {
            if let Action::Output(message) = action {
                if events.send(Event::Message(Box::new(message))).is_err() {
                    return;
                }
            }
        }
        let _ = events.send(Event::Ended);
    });
    1
}

impl Studio {
    /// The application for a session without a window. It keeps no layout of
    /// a window, and starts no work of its own accord.
    fn without_window() -> Self {
        let mut studio = Self {
            document_persistence: Default::default(),
            mcp_enabled: true,
            auto_index: false,
            ..Self::default()
        };
        studio.project.alone = true;
        studio
    }

    fn status_value(&mut self) -> Value {
        let (reply, answer) = mpsc::channel();
        let _ = self.handle_api(crate::native_api::ApiRequest {
            command: ApiCommand::Status,
            reply,
        });
        answer.try_recv().unwrap_or_default()
    }

    /// Whether the status shows work that is under way.
    fn at_work(&mut self) -> bool {
        let status = self.status_value();
        !crate::mcp::busy(&status["result"]).is_empty()
    }

    /// Answer what a session asks, in the window or without one.
    pub(crate) fn answer_command(&mut self, ask: Ask) -> Task<Message> {
        match ask {
            Ask::Api(command, reply) => {
                match serde_json::from_value::<ApiCommand>(command) {
                    Ok(command) => {
                        return self.update(Message::ApiRequest(crate::native_api::ApiRequest {
                            command,
                            reply,
                        }))
                    }
                    Err(error) => {
                        let _ = reply.send(json!({"ok": false, "error": error.to_string()}));
                    }
                }
                Task::none()
            }
            Ask::Front(reply) => {
                let _ = reply.send((self.project_path(), self.project_unsaved()));
                Task::none()
            }
            Ask::New(reply) => {
                let task = self.file_action(crate::file_view::FileAction::NewWorkspace);
                self.measure.current = None;
                self.measure.mode = None;
                if self.project.alone {
                    // Here the views are those of the project and of nobody
                    // else, so they go with it.
                    self.views.list.clear();
                    self.drawing_view.replace_saved(Vec::new());
                    self.layouts.list.clear();
                }
                let _ = reply.send(());
                task
            }
            Ask::Moment(with_file, reply) => {
                let _ = reply.send(self.project_state(with_file));
                Task::none()
            }
            Ask::PutBack(state, reply) => {
                let task = self.restore_project_state(&state);
                let _ = reply.send(());
                task
            }
            Ask::Preview(reply) => {
                let _ = reply.send(self.plan_image());
                Task::none()
            }
            // Only a session without a window asks this.
            Ask::Idle(reply) => {
                let _ = reply.send(());
                Task::none()
            }
        }
    }

    /// The visible scans from above as an SVG image, from a sample.
    fn plan_image(&self) -> String {
        const MOST: usize = 6_000;
        const SIDE: f64 = 800.0;
        let shown: Vec<_> = self.clouds.iter().filter(|entry| entry.visible).collect();
        let total: usize = shown.iter().map(|entry| entry.cloud.points.len()).sum();
        let step = total.div_ceil(MOST).max(1);
        let filter = self.mesh_filter();
        let mut points = Vec::new();
        for entry in shown {
            let cloud = &entry.cloud;
            // Keep the first visible point of each group. A regular thinning
            // can delete precisely the points a fixed stride would visit.
            for (group, ordinals) in cloud
                .points
                .chunks(step)
                .zip(cloud.point_ordinals.chunks(step))
            {
                let candidate = group.iter().zip(ordinals).find_map(|(&point, &ordinal)| {
                    let record = pointcloud_core::IndexedPoint { point, ordinal };
                    if !entry.record_visible(record) {
                        return None;
                    }
                    let record = entry.transform.record(record);
                    filter.accepts(&record.point).then_some(record)
                });
                if let Some(record) = candidate {
                    let point = entry
                        .colours
                        .as_ref()
                        .map_or(record, |colours| colours.paint(record))
                        .point;
                    points.push((point.xyz, point.rgb));
                }
            }
        }
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for (xyz, _) in &points {
            for axis in 0..2 {
                low[axis] = low[axis].min(xyz[axis]);
                high[axis] = high[axis].max(xyz[axis]);
            }
        }
        let size = (high[0] - low[0]).max(high[1] - low[1]);
        let scale = if size.is_finite() && size > 0.0 {
            (SIDE - 20.0) / size
        } else {
            1.0
        };
        let mut image = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {SIDE} {SIDE}\"><rect width=\"{SIDE}\" height=\"{SIDE}\" fill=\"#fff\"/>"
        );
        for (xyz, rgb) in points {
            let [red, green, blue] = rgb.unwrap_or([60, 60, 60]);
            image.push_str(&format!(
                "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"1.5\" fill=\"#{red:02x}{green:02x}{blue:02x}\"/>",
                10.0 + (xyz[0] - low[0]) * scale,
                SIDE - 10.0 - (xyz[1] - low[1]) * scale,
            ));
        }
        image.push_str("</svg>");
        image
    }
}
