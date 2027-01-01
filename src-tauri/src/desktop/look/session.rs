//! The one desktop session of this process (spec 126 FR-010 to FR-015). It only looks: the
//! library's session is never asked to run a step.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use haex_desktop_control::{
    AccessOptions, Backend, Error, Event, Look, LookResult, ScreenInfo, Session, SessionOptions,
    SessionState,
};
use tokio::sync::broadcast::error::RecvError;

use crate::agent_profiles::Subject;
use crate::chat::tools::action_tool::ActionEffect;
use crate::desktop::control::{DesktopSessionView, Running};
use crate::locks::lock_or_recover;
use crate::mcp_server::grants::{covers_whole_area, DesktopLevel, Rights};

/// How long a picture waits for the window to cover what it hides.
const COVER_WAIT: Duration = Duration::from_secs(3);

/// A picture is made to fit into this, which the models read without scaling it down again.
const FIT: (u32, u32) = (1568, 1568);

/// Hears every change of the session.
pub type Changed = Arc<dyn Fn(Option<DesktopSessionView>) + Send + Sync>;

/// Makes the options of a new session; a test keeps the device's lock in its own directory.
pub type Options = Box<dyn Fn() -> SessionOptions + Send + Sync>;

struct Active {
    id: u64,
    session: Arc<Session>,
    purpose: String,
    hides_passwords: bool,
    /// The window said it shows the cover.
    covered: bool,
    /// The window said a tab of a covered app is open.
    passwords_open: bool,
    /// Whose rights the session runs under.
    subject: Option<Subject>,
}

#[derive(Default)]
enum Slot {
    #[default]
    Idle,
    /// The system's dialog may be open. With what the session will hide and whose rights it will
    /// run under.
    Starting(u64, bool, Option<Subject>),
    Running(Active),
}

struct Inner {
    backend: Arc<dyn Backend>,
    options: Options,
    slot: Mutex<Slot>,
    changed: Changed,
    last: AtomicU64,
    /// How often the window reported an open tab of a covered app.
    passwords_opened: AtomicU64,
}

/// Cheap to clone.
#[derive(Clone)]
pub struct Sessions(Arc<Inner>);

impl Sessions {
    pub fn new(backend: Arc<dyn Backend>, options: Options, changed: Changed) -> Self {
        Self(Arc::new(Inner {
            backend,
            options,
            slot: Mutex::new(Slot::Idle),
            changed,
            last: AtomicU64::new(0),
            passwords_opened: AtomicU64::new(0),
        }))
    }

    /// The screens of the running session, `None` without one.
    pub fn screens(&self) -> Option<Vec<ScreenInfo>> {
        self.running().map(|session| session.screens().to_vec())
    }

    /// Asks the system for the screen and starts a session. [`Error::Busy`] while one starts or
    /// runs.
    pub async fn start(
        &self,
        purpose: &str,
        hides_passwords: bool,
        subject: Option<Subject>,
    ) -> Result<Vec<ScreenInfo>, Error> {
        let id = self.0.last.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut slot = lock_or_recover(&self.0.slot);
            if !matches!(*slot, Slot::Idle) {
                return Err(Error::Busy);
            }
            *slot = Slot::Starting(id, hides_passwords, subject.clone());
        }
        // Frees the slot again when the start fails or the turn is cancelled.
        let _starting = Starting(&self.0, id);
        // Looking only: the system is not asked for the right to operate.
        let mut access = AccessOptions::default();
        access.screen_only = true;
        let screen = self.0.backend.access(access).await?;
        let session = Session::start(screen, (self.0.options)())
            .await
            .map_err(|not_started| not_started.error)?;
        let screens = session.screens().to_vec();
        let events = session.events();
        {
            let mut slot = lock_or_recover(&self.0.slot);
            // Stopped while the system's dialog was open.
            if !matches!(*slot, Slot::Starting(at, ..) if at == id) {
                return Err(Error::Stopped);
            }
            *slot = Slot::Running(Active {
                id,
                session: Arc::new(session),
                purpose: purpose.to_owned(),
                hides_passwords,
                covered: false,
                passwords_open: false,
                subject,
            });
        }
        self.watch(id, events);
        // What ended it before the events were followed is only in the state.
        if self
            .running()
            .is_some_and(|s| s.state() == SessionState::Ended)
        {
            self.end_if(id);
            return Err(Error::Stopped);
        }
        self.tell();
        Ok(screens)
    }

    /// The screen as it is now. Nothing is stored (FR-020).
    pub async fn look(&self, always: bool) -> Result<LookResult, Error> {
        let session = self.running().ok_or(Error::Stopped)?;
        session
            .look(Look {
                fit: Some(FIT),
                always,
                ..Look::default()
            })
            .await
    }

    /// Ends the session, also one that is still starting. Never waits.
    pub fn end(&self) {
        let ended = std::mem::take(&mut *lock_or_recover(&self.0.slot));
        if let Slot::Running(active) = &ended {
            active.session.stop();
        }
        if !matches!(ended, Slot::Idle) {
            self.tell();
        }
    }

    /// Ends the session `id` and no later one.
    fn end_if(&self, id: u64) {
        let ended = {
            let mut slot = lock_or_recover(&self.0.slot);
            match &*slot {
                Slot::Running(active) if active.id == id => std::mem::take(&mut *slot),
                _ => return,
            }
        };
        if let Slot::Running(active) = &ended {
            active.session.stop();
        }
        self.tell();
    }

    /// Waits for the cover of a session that hides something; `false` when none came.
    pub async fn wait_for_cover(&self) -> bool {
        let ready = || match &*lock_or_recover(&self.0.slot) {
            Slot::Running(active) => !active.hides_passwords || active.covered,
            _ => true,
        };
        tokio::time::timeout(COVER_WAIT, async {
            while !ready() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .is_ok()
    }

    /// Which session runs: two equal readings mean the same one.
    pub fn current(&self) -> Option<u64> {
        match &*lock_or_recover(&self.0.slot) {
            Slot::Running(active) => Some(active.id),
            _ => None,
        }
    }

    /// Also of a session that is still starting.
    pub fn hides_passwords(&self) -> bool {
        match &*lock_or_recover(&self.0.slot) {
            Slot::Running(active) => active.hides_passwords,
            Slot::Starting(_, hides, _) => *hides,
            Slot::Idle => false,
        }
    }

    /// Unchanged between two readings: the window reported no open tab of a covered app meanwhile.
    pub fn passwords_opened(&self) -> u64 {
        self.0.passwords_opened.load(Ordering::SeqCst)
    }

    /// A session that hides passwords, while the window has a tab open that would show them.
    pub fn shows_passwords(&self) -> bool {
        matches!(&*lock_or_recover(&self.0.slot),
            Slot::Running(active) if active.hides_passwords && active.passwords_open)
    }

    fn running(&self) -> Option<Arc<Session>> {
        match &*lock_or_recover(&self.0.slot) {
            Slot::Running(active) => Some(active.session.clone()),
            _ => None,
        }
    }

    fn tell(&self) {
        (self.0.changed)(Running::view(self));
    }

    /// Ends the session with what the system or the library ends it with (FR-015).
    fn watch(&self, id: u64, mut events: tokio::sync::broadcast::Receiver<Event>) {
        let sessions = self.clone();
        tokio::spawn(async move {
            loop {
                let event = match events.recv().await {
                    Ok(event) => event,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                };
                if !sessions.is_current(id) {
                    break;
                }
                match event {
                    Event::ScreenLocked | Event::SharingEnded | Event::Stopped => {
                        sessions.end_if(id);
                        break;
                    }
                    _ => sessions.tell(),
                }
            }
        });
    }

    fn is_current(&self, id: u64) -> bool {
        matches!(&*lock_or_recover(&self.0.slot), Slot::Running(active) if active.id == id)
    }
}

impl Running for Sessions {
    fn view(&self) -> Option<DesktopSessionView> {
        match &*lock_or_recover(&self.0.slot) {
            Slot::Running(active) => Some(DesktopSessionView {
                purpose: active.purpose.clone(),
                paused: active.session.state() == SessionState::Paused,
                hides_passwords: active.hides_passwords,
            }),
            _ => None,
        }
    }

    fn stop(&self) {
        self.end();
    }

    fn covered(&self, passwords_open: bool) {
        if let Slot::Running(active) = &mut *lock_or_recover(&self.0.slot) {
            active.covered = true;
            active.passwords_open = passwords_open;
        }
        // After the flag: who reads the new count also finds the tab.
        if passwords_open {
            self.0.passwords_opened.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn subject(&self) -> Option<Subject> {
        match &*lock_or_recover(&self.0.slot) {
            Slot::Running(active) => active.subject.clone(),
            Slot::Starting(_, _, subject) => subject.clone(),
            Slot::Idle => None,
        }
    }

    fn rights_changed(&self, of: Option<&Subject>, rights: &Rights) {
        // These rights were read for a session that has ended; a newer one was started under
        // the rights as they are.
        if Running::subject(self).as_ref() != of {
            return;
        }
        let may_see_passwords = covers_whole_area(rights, "passwords", ActionEffect::Read);
        let allowed = rights.desktop != DesktopLevel::Off;
        if !allowed || (!may_see_passwords && !self.hides_passwords()) {
            self.end();
        }
    }

    fn resume(&self) -> Result<(), String> {
        let Some(session) = self.running() else {
            return Ok(());
        };
        session.resume().map_err(|error| error.to_string())?;
        self.tell();
        Ok(())
    }
}

struct Starting<'a>(&'a Inner, u64);

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        let mut slot = lock_or_recover(&self.0.slot);
        if matches!(*slot, Slot::Starting(at, ..) if at == self.1) {
            *slot = Slot::Idle;
        }
    }
}
