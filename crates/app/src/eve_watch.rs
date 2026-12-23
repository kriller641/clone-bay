//! Looks every few seconds whether EVE is running, on a thread of its own,
//! so the screens can say so before the user has done any work.
//!
//! This is only a hint. Nothing is allowed or refused because of it: every
//! copy, save and restore checks for itself at the moment it writes.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use clone_bay_core::platform::EveStatus;

use crate::services::{EveHint, Wake};

/// How much of the user's attention the window has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention {
    /// It is the window they are working in.
    Focused,
    /// They are working in another one.
    Background,
    /// It is minimised, so there is nobody to tell.
    Minimised,
}

/// What the watching thread and the window tell each other.
struct Shared {
    /// Whether EVE was running at the last look. Not knowing counts as no:
    /// a hint that may be wrong is worse than none.
    running: bool,
    attention: Attention,
    /// Look without waiting for the next turn.
    look_now: bool,
    /// The window has gone.
    stopped: bool,
}

pub struct EveWatch {
    shared: Arc<(Mutex<Shared>, Condvar)>,
}

/// The shared state, whatever happened to a thread that held it: each field
/// stands on its own, so none can be left half changed.
fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl EveWatch {
    /// Starts looking. `wake` is called when the answer changes.
    pub fn start(hint: EveHint, wake: Wake) -> Self {
        let shared = Arc::new((
            Mutex::new(Shared {
                running: false,
                attention: Attention::Focused,
                look_now: true,
                stopped: false,
            }),
            Condvar::new(),
        ));
        let watching = Arc::clone(&shared);
        thread::spawn(move || {
            let (state, changed) = &*watching;
            while wait_for_turn(state, changed, &hint) {
                // Not held while looking, so the window never waits for it.
                let running = (hint.status)() == EveStatus::Running;
                let mut state = lock(state);
                if state.running != running {
                    state.running = running;
                    wake();
                }
            }
        });
        Self { shared }
    }

    /// Whether EVE was running at the last look.
    pub fn running(&self) -> bool {
        lock(&self.shared.0).running
    }

    /// Looks less often while the user is elsewhere and not at all while the
    /// window is minimised, and looks at once when they are back.
    pub fn set_attention(&self, attention: Attention) {
        let mut state = lock(&self.shared.0);
        if state.attention == attention {
            return;
        }
        // Going from the window to another one is no reason to look.
        state.look_now |=
            attention == Attention::Focused || state.attention == Attention::Minimised;
        state.attention = attention;
        self.shared.1.notify_all();
    }
}

/// Waits until it is time to look again. Returns whether to look at all: not
/// once the window has gone.
fn wait_for_turn(state: &Mutex<Shared>, changed: &Condvar, hint: &EveHint) -> bool {
    let last = Instant::now();
    let mut state = lock(state);
    loop {
        if state.stopped {
            return false;
        }
        let every = match state.attention {
            Attention::Focused => hint.every,
            Attention::Background => hint.every_in_background,
            Attention::Minimised => {
                state = changed.wait(state).unwrap_or_else(PoisonError::into_inner);
                continue;
            }
        };
        let left = every.saturating_sub(last.elapsed());
        if state.look_now || left.is_zero() {
            state.look_now = false;
            return true;
        }
        state = changed
            .wait_timeout(state, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

impl Drop for EveWatch {
    fn drop(&mut self) {
        lock(&self.shared.0).stopped = true;
        self.shared.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;

    /// A stand-in for EVE: what it says, and how often it was asked.
    struct Fake {
        status: Mutex<EveStatus>,
        looks: AtomicUsize,
        wakes: AtomicUsize,
    }

    /// Looks every `every`, and never by itself in the background.
    fn watch(status: EveStatus, every: Duration) -> (Arc<Fake>, EveWatch) {
        watch_both(status, every, NEVER)
    }

    fn watch_both(
        status: EveStatus,
        every: Duration,
        every_in_background: Duration,
    ) -> (Arc<Fake>, EveWatch) {
        let fake = Arc::new(Fake {
            status: Mutex::new(status),
            looks: AtomicUsize::new(0),
            wakes: AtomicUsize::new(0),
        });
        let (asked, woken) = (Arc::clone(&fake), Arc::clone(&fake));
        let hint = EveHint {
            status: Arc::new(move || {
                asked.looks.fetch_add(1, Ordering::SeqCst);
                *asked.status.lock().unwrap()
            }),
            every,
            every_in_background,
        };
        let wake: Wake = Arc::new(move || {
            woken.wakes.fetch_add(1, Ordering::SeqCst);
        });
        (fake, EveWatch::start(hint, wake))
    }

    fn until(what: &str, ready: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready() {
            assert!(Instant::now() < deadline, "timed out waiting until {what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    const SOON: Duration = Duration::from_millis(5);
    /// Longer than any test runs.
    const NEVER: Duration = Duration::from_secs(3600);

    fn looks(fake: &Fake) -> usize {
        fake.looks.load(Ordering::SeqCst)
    }

    #[test]
    fn it_follows_eve_starting_and_closing_and_wakes_the_window_only_then() {
        let (fake, watch) = watch(EveStatus::NotRunning, SOON);
        until("it has looked a few times", || looks(&fake) >= 3);
        assert!(!watch.running());
        assert_eq!(fake.wakes.load(Ordering::SeqCst), 0);

        *fake.status.lock().unwrap() = EveStatus::Running;
        until("it has seen EVE start", || watch.running());
        let after = looks(&fake);
        until("it has looked again", || looks(&fake) >= after + 3);
        assert_eq!(fake.wakes.load(Ordering::SeqCst), 1);

        // Not being able to tell takes the notice away too.
        *fake.status.lock().unwrap() = EveStatus::Unknown;
        until("the notice has gone", || !watch.running());
        until("the window was told", || {
            fake.wakes.load(Ordering::SeqCst) == 2
        });
    }

    #[test]
    fn it_does_not_look_while_minimised_and_looks_when_back() {
        let (fake, watch) = watch(EveStatus::NotRunning, SOON);
        until("it has looked", || looks(&fake) >= 1);
        watch.set_attention(Attention::Minimised);
        // A look under way when it was minimised may still finish.
        thread::sleep(Duration::from_millis(50));
        let paused_at = looks(&fake);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(looks(&fake), paused_at);
        watch.set_attention(Attention::Focused);
        until("it looks again", || looks(&fake) > paused_at);
    }

    #[test]
    fn coming_back_does_not_wait_for_the_next_turn() {
        let (fake, watch) = watch(EveStatus::NotRunning, NEVER);
        until("it has looked once", || looks(&fake) == 1);
        // Leaving isn't a reason to look; coming back is.
        watch.set_attention(Attention::Background);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(looks(&fake), 1);
        watch.set_attention(Attention::Focused);
        until("it looks at once", || looks(&fake) == 2);
        // So is being shown again, even if another window has the focus.
        watch.set_attention(Attention::Minimised);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(looks(&fake), 2);
        watch.set_attention(Attention::Background);
        until("it looks at once", || looks(&fake) == 3);
    }

    #[test]
    fn in_the_background_it_looks_at_the_slower_pace() {
        // The other way round here, so that looking on proves which is used.
        let (fake, watch) = watch_both(EveStatus::NotRunning, NEVER, SOON);
        until("it has looked once", || looks(&fake) == 1);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(looks(&fake), 1);
        watch.set_attention(Attention::Background);
        until("it keeps looking", || looks(&fake) >= 4);
    }

    #[test]
    fn it_stops_looking_when_the_window_has_gone() {
        let (fake, watch) = watch(EveStatus::NotRunning, NEVER);
        until("it has looked once", || looks(&fake) == 1);
        // The thread holds the only other copy of the status closure.
        let held = Arc::strong_count(&fake);
        drop(watch);
        until("the thread has ended", || Arc::strong_count(&fake) < held);
        assert_eq!(looks(&fake), 1);
    }
}
