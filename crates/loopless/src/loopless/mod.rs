//! `loopless`: the factory harness. It runs any agent command on one standard work item,
//! observes from outside, and writes a session report (`spec/`). `loopless bench` reads the same report.
//!
//! The contracts live in `spec/` (JSON Schemas, rules, examples). This module is their
//! reference implementation: `schema` and `rules` check documents, `harness` makes reports,
//! `hooks` and `backend` carry the events to a tracker.

pub mod backend;
pub mod consume;
pub mod demo;
pub mod extract;
pub mod harness;
pub mod hooks;
pub mod item;
pub mod pilot;
pub mod plugin;
pub mod resources;
pub mod rules;
pub mod schema;
pub mod stage;
pub mod summary;
pub mod util;
