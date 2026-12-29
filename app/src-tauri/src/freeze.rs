//! The freeze recorder (spec 035): a small local log of whether the window and
//! the page were still working, so a freeze can be read afterwards.
//!
//! It runs on its own thread, so it keeps writing while the rest is stuck. It
//! records screen routes, command names, counts and times. Never any data.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;

/// What the page reports about itself once a second.
#[derive(Debug, Clone, Default, Deserialize, specta::Type)]
pub struct PageBeat {
    /// The screen's route, such as `/accounts/[id]`: never a real ID.
    route: String,
    visible: bool,
    focused: bool,
    /// How long since the previous beat, as the page's own timer saw it.
    gap_ms: u32,
    /// How long the page waited for a frame to be drawn; `None` if none was.
    frame_ms: Option<u32>,
    /// Clicks and key presses since the previous beat (only how many).
    inputs: u32,
    /// Pointer movements since the previous beat.
    moves: u32,
}

pub enum Event {
    /// The page's report, and whether NeWT's window is the key window.
    Beat(PageBeat, Option<bool>),
    /// Something else worth a line, such as a focus repair. Never any data.
    Note(String),
    CommandStarted(String),
    CommandReturned,
    /// The window's thread answered a ping.
    Pong,
}

/// A file is moved aside at this size, and one older file is kept. At one short
/// line a second the two hold about ten hours of running.
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const TICK: Duration = Duration::from_millis(500);
const WINDOW_LIMIT: Duration = Duration::from_secs(2);
const PAGE_LIMIT: Duration = Duration::from_secs(4);
const COMMAND_LIMIT: Duration = Duration::from_secs(1);

/// Decides what to write. Time is passed in, so tests need no waiting.
#[derive(Default)]
struct Watch {
    command: Option<(String, Instant)>,
    last_command: String,
    ping_sent: Option<Instant>,
    window_stalled: bool,
    last_beat: Option<(PageBeat, Instant)>,
    page_stalled: bool,
    last_tick: Option<Instant>,
}

impl Watch {
    fn event(&mut self, event: Event, now: Instant) -> Option<String> {
        match event {
            Event::Note(line) => Some(line),
            Event::CommandStarted(name) => {
                self.command = Some((name, now));
                None
            }
            Event::CommandReturned => {
                let (name, started) = self.command.take()?;
                let took = now.duration_since(started);
                self.last_command = name;
                (took >= COMMAND_LIMIT).then(|| {
                    format!(
                        "STALL command {} held the window thread for {} ms",
                        self.last_command,
                        took.as_millis()
                    )
                })
            }
            Event::Pong => {
                let sent = self.ping_sent.take()?;
                std::mem::take(&mut self.window_stalled).then(|| {
                    format!(
                        "window thread answered again after {} ms",
                        now.duration_since(sent).as_millis()
                    )
                })
            }
            Event::Beat(beat, window_focused) => {
                let silent = self
                    .last_beat
                    .as_ref()
                    .map(|(_, at)| now.duration_since(*at));
                let again = match silent {
                    Some(silent) if std::mem::take(&mut self.page_stalled) => {
                        format!(" (page heard again after {} ms)", silent.as_millis())
                    }
                    _ => String::new(),
                };
                let frame = beat
                    .frame_ms
                    .map_or_else(|| "none".to_string(), |ms| format!("{ms}"));
                let window = window_focused.map_or("?", |f| if f { "1" } else { "0" });
                let line = format!(
                    "page {} visible={} focused={} window={window} gap={} frame={frame} inputs={} moves={} last={}{again}",
                    beat.route,
                    u8::from(beat.visible),
                    u8::from(beat.focused),
                    beat.gap_ms,
                    beat.inputs,
                    beat.moves,
                    self.last_command,
                );
                self.last_beat = Some((beat, now));
                Some(line)
            }
        }
    }

    /// Returns what to write, and whether to ping the window's thread.
    fn tick(&mut self, now: Instant) -> (Vec<String>, bool) {
        let mut lines = Vec::new();
        // This thread not running for a while (sleep, App Nap or the whole
        // system stalling) says nothing about the app, so the silences it was
        // timing start over. Nothing else is forgotten.
        if let Some(gap) = self
            .last_tick
            .replace(now)
            .map(|last| now.duration_since(last))
            .filter(|gap| *gap > Duration::from_secs(5))
        {
            lines.push(format!(
                "STALL recorder itself did not run for {} ms (sleep, App Nap or system stall)",
                gap.as_millis()
            ));
            if self.ping_sent.is_some() {
                self.ping_sent = Some(now);
            }
            if let Some((_, at)) = &mut self.last_beat {
                *at = now;
            }
        }
        if let Some(sent) = self.ping_sent
            && !self.window_stalled
            && now.duration_since(sent) >= WINDOW_LIMIT
        {
            self.window_stalled = true;
            let running = self.command.as_ref().map_or("none", |(name, _)| name);
            lines.push(format!(
                "STALL window thread not answering; command running: {running}; last: {}",
                self.last_command
            ));
        }
        if let Some((beat, at)) = &self.last_beat
            && !self.page_stalled
            && beat.visible
            && now.duration_since(*at) >= PAGE_LIMIT
        {
            self.page_stalled = true;
            lines.push(format!(
                "STALL no word from the page on {}; last command: {}",
                beat.route, self.last_command
            ));
        }
        let ping = self.ping_sent.is_none();
        if ping {
            self.ping_sent = Some(now);
        }
        (lines, ping)
    }
}

/// Appends `line`, stamped with the local time, moving a full file aside first.
fn append(path: &Path, line: &str) -> std::io::Result<()> {
    if fs::metadata(path).is_ok_and(|m| m.len() >= MAX_BYTES) {
        fs::rename(path, path.with_extension("old.log"))?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(
        file,
        "{} {line}",
        newt_core::screens::now_local().format("%F %T%.3f")
    )
}

/// Starts the recorder thread writing to `freeze.log` in `dir`, and returns
/// where to send it events. `ping` must ask the window's thread to send
/// [`Event::Pong`].
pub fn start(dir: PathBuf, ping: impl Fn(Sender<Event>) + Send + 'static) -> Sender<Event> {
    let (events, received) = mpsc::channel();
    let answers = events.clone();
    thread::spawn(move || {
        let path = dir.join("freeze.log");
        if let Err(error) = fs::create_dir_all(&dir).and_then(|()| append(&path, "start")) {
            eprintln!("Could not start the freeze recorder: {error}");
            return;
        }
        let mut watch = Watch::default();
        let mut next_tick = Instant::now();
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            let lines = match received.recv_timeout(wait) {
                Ok(event) => watch.event(event, Instant::now()).into_iter().collect(),
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    next_tick = now + TICK;
                    let (lines, send_ping) = watch.tick(now);
                    if send_ping {
                        ping(answers.clone());
                    }
                    lines
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            for line in lines {
                // A log that can't be written must not disturb the app.
                let _ = append(&path, &line);
            }
        }
    });
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beat() -> PageBeat {
        PageBeat {
            route: "/dashboard".to_string(),
            visible: true,
            focused: true,
            gap_ms: 1000,
            frame_ms: Some(12),
            inputs: 0,
            moves: 3,
        }
    }

    fn after(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    /// Ticks every second up to `secs`, answering every ping.
    fn healthy(watch: &mut Watch, start: Instant, secs: u64) -> Vec<String> {
        let mut lines = Vec::new();
        for s in 0..=secs {
            let (said, ping) = watch.tick(after(start, s));
            lines.extend(said);
            if ping {
                lines.extend(watch.event(Event::Pong, after(start, s)));
            }
        }
        lines
    }

    #[test]
    fn a_beat_is_written_with_the_last_command() {
        let mut watch = Watch::default();
        let start = Instant::now();
        watch.event(Event::CommandStarted("dashboard_screen".into()), start);
        assert_eq!(watch.event(Event::CommandReturned, start), None);
        let line = watch
            .event(Event::Beat(beat(), Some(true)), start)
            .expect("line");
        assert_eq!(
            line,
            "page /dashboard visible=1 focused=1 window=1 gap=1000 frame=12 inputs=0 moves=3 \
             last=dashboard_screen"
        );
    }

    #[test]
    fn a_silent_page_is_reported_once_and_its_return_too() {
        let mut watch = Watch::default();
        let start = Instant::now();
        watch.event(Event::Beat(beat(), Some(true)), start);
        let said = healthy(&mut watch, start, 10);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with("STALL no word from the page on /dashboard"));
        let line = watch
            .event(Event::Beat(beat(), Some(true)), after(start, 11))
            .expect("line");
        assert!(
            line.ends_with("(page heard again after 11000 ms)"),
            "{line}"
        );
    }

    #[test]
    fn a_hidden_page_may_be_quiet() {
        let mut watch = Watch::default();
        let start = Instant::now();
        let hidden = PageBeat {
            visible: false,
            ..beat()
        };
        watch.event(Event::Beat(hidden, Some(true)), start);
        assert!(healthy(&mut watch, start, 10).is_empty());
    }

    #[test]
    fn a_blocked_window_thread_names_the_running_command() {
        let mut watch = Watch::default();
        let start = Instant::now();
        assert!(watch.tick(start).1);
        watch.event(Event::CommandStarted("history_screen".into()), start);
        let (lines, ping) = watch.tick(after(start, 3));
        assert!(!ping, "one ping at a time");
        assert_eq!(
            lines,
            ["STALL window thread not answering; command running: history_screen; last: "]
        );
        assert!(watch.tick(after(start, 4)).0.is_empty());
        let slow = watch.event(Event::CommandReturned, after(start, 5));
        assert_eq!(
            slow.as_deref(),
            Some("STALL command history_screen held the window thread for 5000 ms")
        );
        let back = watch.event(Event::Pong, after(start, 5));
        assert_eq!(
            back.as_deref(),
            Some("window thread answered again after 5000 ms")
        );
    }

    #[test]
    fn after_a_pause_of_its_own_it_still_reports_a_silent_page() {
        let mut watch = Watch::default();
        let start = Instant::now();
        watch.event(Event::Beat(beat(), Some(true)), start);
        watch.tick(start);
        let (lines, _) = watch.tick(after(start, 600));
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("STALL recorder itself did not run for 600000 ms"));
        let (lines, _) = watch.tick(after(start, 604));
        assert!(
            lines.iter().any(|l| l.contains("no word from the page")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_full_log_is_moved_aside() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("freeze.log");
        fs::write(&path, vec![b'x'; MAX_BYTES as usize]).expect("fill");
        append(&path, "next").expect("append");
        assert!(dir.path().join("freeze.old.log").exists());
        assert!(fs::read_to_string(&path).expect("read").ends_with("next\n"));
    }
}
