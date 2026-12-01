//! UI-agnostic file system core shared by Luna's native front end.

pub mod archive;
pub mod clipboard;
pub mod default_fm;
pub mod dnd;
mod error;
pub mod format;
pub mod install;
pub mod list;
pub mod ops;
pub mod ops_track;
mod ops_undo;
pub mod path;
pub mod places;
pub mod popup;
pub mod preview;
pub mod preview_handler;
pub mod recent;
pub mod recycle;
pub mod search;
pub mod settings;
pub mod shellmenu;
pub mod shellx;
pub mod sort;
pub mod thumb_proc;
pub mod thumbs;
pub mod update;
pub mod watch;
pub mod winreg;

pub use error::CoreError;
pub use list::{stream_dir, CancelToken, FileEntry};
