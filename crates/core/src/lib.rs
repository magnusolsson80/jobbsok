//! Jobbsök core: storage, settings and the job pipeline. No UI code lives here.
pub mod assess;
pub mod assess_pick;
pub mod background;
pub mod careers;
pub mod claude;
pub mod compose;
pub mod config;
pub mod docx;
pub mod jobtech;
pub mod letter;
pub mod mail;
pub mod manual;
pub mod markup;
pub mod matching;
pub mod rules;
pub mod reminders;
pub mod runner;
pub mod schedule;
pub mod settings;
pub mod tailor;
pub mod paths;
pub mod prep;
pub mod profile;
pub mod store;

pub use store::{Job, JobRow, Store, STAGES};
