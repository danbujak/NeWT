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
    /// NeWT has been active once, so the launch fault isn't there.
    was_active: bool,
}

impl Deafness {
    /// Takes one look, and says whether to repair now.
    pub fn look(&mut self, active: bool, deaf: bool, now: Instant) -> bool {
        self.was_active |= active;
        if self.was_active || !deaf {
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

/// The app the system has in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Only macOS looks, so elsewhere the other variants are never made.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Front {
    Newt,
    Dock,
    Other,
}

/// What to do on one look while taking the front back from the Dock.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// The Dock doesn't have it yet, so asking would change nothing.
    Wait,
    Ask,
    /// NeWT is active, or the user has picked another app.
    Stop,
}

/// `passed` says the Dock has been seen in front.
pub fn take_back_step(front: Front, active: bool, passed: bool) -> Step {
    match front {
        Front::Other => Step::Stop,
        Front::Dock => Step::Ask,
        Front::Newt if !passed => Step::Wait,
        Front::Newt if active => Step::Stop,
        Front::Newt => Step::Ask,
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::Front;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSRunningApplication, NSWorkspace,
    };
    use objc2_foundation::NSString;

    const DOCK: &str = "com.apple.dock";

    /// Whether NeWT thinks it is the active app. `false` off the window's
    /// thread.
    pub fn is_active() -> bool {
        MainThreadMarker::new()
            .is_some_and(|main| NSApplication::sharedApplication(main).isActive())
    }

    /// The system says NeWT is in front, but NeWT doesn't think it is active.
    /// `false` off the window's thread.
    pub fn is_deaf() -> bool {
        MainThreadMarker::new().is_some() && front() == Front::Newt && !is_active()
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

    pub fn front() -> Front {
        let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
            return Front::Other;
        };
        if u32::try_from(app.processIdentifier()) == Ok(std::process::id()) {
            Front::Newt
        } else if app
            .bundleIdentifier()
            .is_some_and(|id| id.to_string() == DOCK)
        {
            Front::Dock
        } else {
            Front::Other
        }
    }
}

/// The fault has only been seen on macOS.
#[cfg(not(target_os = "macos"))]
mod system {
    use super::Front;

    pub fn is_active() -> bool {
        false
    }

    pub fn is_deaf() -> bool {
        false
    }

    pub fn hand_to_dock() -> bool {
        false
    }

    pub fn front() -> Front {
        Front::Other
    }
}

pub use system::{front, hand_to_dock, is_active, is_deaf};

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_passing_moment_is_left_alone() {
        let (mut deafness, start) = (Deafness::default(), Instant::now());
        assert!(!deafness.look(false, true, start));
        assert!(!deafness.look(false, false, after(start, 500)));
        assert!(!deafness.look(false, true, after(start, 1000)));
    }

    #[test]
    fn a_lasting_fault_is_repaired_a_few_times_at_most() {
        let (mut deafness, start) = (Deafness::default(), Instant::now());
        let repairs = (0..20)
            .filter(|second| deafness.look(false, true, after(start, second * 1000)))
            .count();
        assert_eq!(repairs, usize::from(MAX_TRIES));
    }

    #[test]
    fn an_app_that_has_been_active_is_never_repaired() {
        let (mut deafness, start) = (Deafness::default(), Instant::now());
        assert!(!deafness.look(true, false, start));
        assert!(!deafness.look(false, true, after(start, 1000)));
        assert!(!deafness.look(false, true, after(start, 5000)));
    }

    #[test]
    fn the_front_is_taken_back_only_once_the_dock_has_it() {
        assert_eq!(take_back_step(Front::Newt, false, false), Step::Wait);
        assert_eq!(take_back_step(Front::Dock, false, true), Step::Ask);
        assert_eq!(take_back_step(Front::Newt, false, true), Step::Ask);
        assert_eq!(take_back_step(Front::Newt, true, true), Step::Stop);
        assert_eq!(take_back_step(Front::Other, false, true), Step::Stop);
    }
}
