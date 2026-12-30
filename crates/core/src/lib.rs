//! Jobbsök core: storage, settings and the job pipeline. No UI code lives here.
pub mod config;
pub mod paths;
pub mod store;

pub use store::{Job, JobRow, Store, STAGES};
