//! Jobbsök core: storage, settings and the job pipeline. No UI code lives here.
pub mod assess;
pub mod claude;
pub mod config;
pub mod jobtech;
pub mod letter;
pub mod mail;
pub mod matching;
pub mod rules;
pub mod runner;
pub mod settings;
pub mod tailor;
pub mod paths;
pub mod prep;
pub mod profile;
pub mod store;

pub use store::{Job, JobRow, Store, STAGES};
