//! Platform-neutral logic for Foyer. See Cargo.toml.

pub mod airing;
pub mod alerts;
pub mod bif;
pub mod buffering;
mod config;
mod format;
mod quality;
pub mod color;
pub mod dlna;
pub mod gcast;
pub mod pair;
pub mod preload;
pub mod refresh;
pub mod remote;
pub mod roulette;
pub mod season;

pub use config::*;
pub use format::*;
pub use quality::*;

use std::sync::OnceLock;

type LogFn = fn(&str);
static LOG: OnceLock<LogFn> = OnceLock::new();

/// The app registers its log writer once at start-up; the core logs through it.
pub fn set_log(f: LogFn) {
    let _ = LOG.set(f);
}

pub(crate) fn log(msg: &str) {
    if let Some(f) = LOG.get() {
        f(msg);
    }
}
