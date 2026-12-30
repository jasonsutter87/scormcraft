//! Pictures of a program while someone uses it: one from just before each
//! click, with where the click was, and one of how it looks at the end. The
//! studio makes a software simulation of them.
//!
//! Nothing is written to disk, and no video is made: only the newest picture
//! of the screen is held until there is a click. Keys are not recorded.
//!
//! On a Mac this uses ScreenCaptureKit, and asks for the Screen Recording
//! permission. Clicks come from a count that macOS keeps for every program and
//! that needs no permission. Other systems can't record yet ([`supported`]).

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as system;
#[cfg(not(target_os = "macos"))]
mod other;
#[cfg(not(target_os = "macos"))]
use other as system;

pub use system::Recording;

/// Most clicks in one recording. Later ones are left out.
pub const MAX_CLICKS: usize = 200;

/// What to take pictures of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Screen(u32),
    Window(u32),
}

/// A screen or a window that can be recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub target: Target,
    /// The program a window belongs to. Empty for a screen.
    pub program: String,
    /// The window's title. Empty for a screen.
    pub title: String,
}

/// Where a click was, as shares (0 to 1) of the picture from its top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Click {
    pub x: f64,
    pub y: f64,
    /// With the right button.
    pub right: bool,
    pub double: bool,
}

/// One picture. The last has no click.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub click: Option<Click>,
}

/// Whether this system can be recorded at all.
pub fn supported() -> bool {
    cfg!(target_os = "macos")
}

/// Whether the person has let this program record the screen.
pub fn allowed() -> bool {
    system::allowed()
}

/// Ask for that. macOS asks once; after that it is up to System Settings, and
/// takes effect when the program is opened again.
pub fn ask() -> bool {
    system::ask()
}

/// The screens, then the windows of other programs, front to back.
pub fn sources() -> Result<Vec<Source>, String> {
    system::sources()
}
