//! A repair for a macOS launch fault (spec 003): the system puts NeWT in front,
//! but NeWT is never told it became active, so hovering works and clicks don't
//! until the user switches to another app and back.

use std::time::{Duration, Instant};

/// How long the fault must be seen before acting: switching apps passes through
/// a moment that looks like it.
const SEEN_FOR: Duration = Duration::from_millis(900);
/// Stop after this many tries in one run, so a repair that can't work doesn't
/// keep moving focus about.
const MAX_TRIES: u8 = 3;

/// Decides when to repair. Time is passed in, so tests need no waiting.
#[derive(Debug, Default)]
pub struct Deafness {
    since: Option<Instant>,
    tries: u8,
}

impl Deafness {
    /// Takes one look, and says whether to repair now.
    pub fn look(&mut self, deaf: bool, now: Instant) -> bool {
        if !deaf {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if self.tries >= MAX_TRIES || now.duration_since(since) < SEEN_FOR {
            return false;
        }
        self.since = None;
        self.tries += 1;
        true
    }
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSRunningApplication, NSWorkspace,
    };
    use objc2_foundation::NSString;

    const DOCK: &str = "com.apple.dock";

    /// The system says NeWT is in front, but NeWT doesn't think it is active.
    /// `false` off the window's thread.
    pub fn is_deaf() -> bool {
        let Some(main) = MainThreadMarker::new() else {
            return false;
        };
        front().is_some_and(|app| is_newt(&app))
            && !NSApplication::sharedApplication(main).isActive()
    }

    /// Hands the front to the Dock, which shows nothing, so that taking it back
    /// is a real switch, as the user's own switching away and back is.
    pub fn hand_to_dock() -> bool {
        let docks = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(DOCK),
        );
        docks
            .firstObject()
            .is_some_and(|dock| dock.activateWithOptions(NSApplicationActivationOptions::empty()))
    }

    /// Whether the front is still NeWT's to take back: not if the user has
    /// picked another app meanwhile.
    pub fn may_take_back() -> bool {
        front().is_some_and(|app| {
            is_newt(&app)
                || app
                    .bundleIdentifier()
                    .is_some_and(|id| id.to_string() == DOCK)
        })
    }

    fn front() -> Option<objc2::rc::Retained<NSRunningApplication>> {
        NSWorkspace::sharedWorkspace().frontmostApplication()
    }

    fn is_newt(app: &NSRunningApplication) -> bool {
        u32::try_from(app.processIdentifier()) == Ok(std::process::id())
    }
}

/// The fault has only been seen on macOS.
#[cfg(not(target_os = "macos"))]
mod system {
    pub fn is_deaf() -> bool {
        false
    }

    pub fn hand_to_dock() -> bool {
        false
    }

    pub fn may_take_back() -> bool {
        false
    }
}

pub use system::{hand_to_dock, is_deaf, may_take_back};

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_passing_moment_is_left_alone() {
        let (mut deafness, start) = (Deafness::default(), Instant::now());
        assert!(!deafness.look(true, start));
        assert!(!deafness.look(false, after(start, 500)));
        assert!(!deafness.look(true, after(start, 1000)));
    }

    #[test]
    fn a_lasting_fault_is_repaired_a_few_times_at_most() {
        let (mut deafness, start) = (Deafness::default(), Instant::now());
        let repairs = (0..20)
            .filter(|second| deafness.look(true, after(start, second * 1000)))
            .count();
        assert_eq!(repairs, usize::from(MAX_TRIES));
    }
}
