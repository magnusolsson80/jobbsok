//! Jobbsök core: storage, settings and the job pipeline. No UI code lives here.
pub mod assess;
pub mod claude;
pub mod config;
pub mod jobtech;
pub mod matching;
pub mod rules;
pub mod runner;
pub mod paths;
pub mod profile;
pub mod store;

pub use store::{Job, JobRow, Store, STAGES};
