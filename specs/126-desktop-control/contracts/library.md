# Contract: the library `haex-desktop-control`

Repository `haex-space/haex-desktop-control`, a workspace of two crates: `haex-desktop-control` (this contract) and
`tauri-plugin-haex-desktop` (permissions and commands for Tauri apps without HaexVault). It knows no model, no provider, no
rights and no approvals (FR-025, FR-026). License as the other public crates of haex-space.

## Entrance

```rust
#[async_trait] // so that `dyn Backend` is possible; the same for `Screen`
pub trait Backend: Send + Sync {
    async fn abilities(&self) -> Abilities;
    /// Asks the system for access; may show the system's dialog.
    async fn access(&self, options: AccessOptions) -> Result<Box<dyn Screen>, Error>;
}

pub fn system() -> Result<Arc<dyn Backend>, Error>; // names the reason (FR-022, FR-023)
pub mod stand_in; // feature "stand-in": a screen in memory for tests

impl Session {
    pub async fn start(screen: Box<dyn Screen>, options: SessionOptions) -> Result<Self, NotStarted>; // gives the screen back
    pub async fn look(&self, options: Look) -> Result<LookResult, Error>; // Picture or Unchanged
    pub async fn elements(&self, window: Option<WindowId>) -> Result<Vec<Element>, Error>;
    pub async fn run(&self, steps: &[Step], picture: Option<PictureId>) -> Report;
    pub fn pause(&self);
    pub fn resume(&self) -> Result<(), Error>; // stays paused if other programs cannot be told
    pub fn stop(&self); // from any thread, never waits
    pub fn events(&self) -> Receiver<Event>;
    pub async fn end(self) -> Option<Box<dyn Screen>>; // stops, and gives the screen back unless the system took it
}

pub fn device_state() -> Result<DeviceState, Error>; // Free { since }, Running, Paused { since }
impl DeviceHold { pub fn take() -> Result<Self, Error>; pub fn held_for(&self) -> Duration; }
```

`AccessOptions` holds an optional restore token; the answer may bring a new one. With `screen_only` the system is not asked for
the right to operate, and the screen takes no input; HaexVault asks this way as long as the agent only looks. `Screen` can be given back by an ended session
and used for the next one (R15).

## Rules the library keeps

1. **One session per device** (FR-014): a lock file in the user's runtime directory, because two programs, or two HaexVault
   windows, are two processes. A crash frees it. A file beside it says whether the session runs, is paused or has ended, and
   since when nothing is on its way to the system any more. `device_state()` reads it for programs that do not own the session.
   **Holding**: while any process has a `DeviceHold`, no session gets anything through. Several can hold at once, the session
   waits for the last, and a crash lets go.
2. **Stop** (FR-011, SC-002): `stop` and `pause` are checked before every single input. A text goes in pieces of 100
   characters, so at most one piece follows a stop. A program is not started either if a stop, a pause or a hold came while it was
   searched. Held keys and buttons are released, also when the session is dropped, and when its caller has gone silent for 5 s. A session
   counts as paused or ended for others only when the system has taken everything that was sent. If the system does not answer
   for that, the access is given up.
   **No reading either**: while a session is paused or held, `look` and `elements` fail with `paused`. The gate is open
   then and the user may look at what the agent must not see.
3. **Positions** belong to a picture. Without its id a step with a position fails with `picture_required`; with one that is not
   the last, or whose place looks different, with `picture_outdated` (R12).
4. **A click needs a confirmed pointer** (R12), else `pointer_not_there`, and nothing is pressed.
5. **A series ends at the first step that fails** (FR-027) and says which.
6. **Password fields** have no value in an element list (FR-018).
7. **No picture is written** to a disk or a log (FR-020). `Debug` of a picture shows its size only.
8. **Typing cannot flood the desktop** (R5, second result): 250 ms after every piece of a text, also when the series was given up
   and in the next session; at most 150 pieces per series, where a line end or a tab is a piece of its own. A series with more is refused with
   `invalid_step` before its first step; the report names the step, and nothing was done.
9. **A key is a key**: a character in a key combination must have a key of its own in the user's layout. A capital letter
   alone is refused with `invalid_step`; with shift or in a shortcut its case does not matter. Text has no such limit.
10. **No access without its ends**: a system that does not tell where the pointer is, or when the screen is locked, gives no access.
11. **Elements** follow the same stop: whether the step may still happen is asked right before the element is operated, after the last
    question to the other program. An element that is gone or is called something else by now fails with `element_gone`, a window
    with another title too. As with pointer and keyboard, nothing is operated behind a Windows window with higher rights.

**What it cannot tell**: when a program does what belongs to a press of an element; it may be after a stop. On Wayland the user's movement is noticed by where the pointer is, not by who moved it. It is missed where
it ends at most 3 pixels to each side of the resting place, or of one the agent used in the last half second.

## Events

`UserMoved`, `ScreenLocked`, `SharingEnded`, `Stopped`. After `UserMoved` the session is paused already.

## Errors

`unsupported`, `permission_missing { what, how }`, `refused` (by the user in the system's dialog), `busy`, `paused`, `stopped`,
`picture_required`, `picture_outdated`, `pointer_not_there`, `element_gone`, `program_not_found`, `invalid_step { what }`,
`system`.
