//! Internals of the `subway` command-line tool: NYC Subway arrivals and service alerts.
//!
//! This library exists to support the `subway` binary and its tests. It is not a
//! stable API: anything here may change in any release. If you want to build on MTA
//! data from Rust, depend on a GTFS-realtime crate directly instead.

pub mod alerts;
pub mod arrivals;
pub mod cli;
pub mod commands;
pub mod config;
pub mod direction;
pub mod feeds;
pub mod fuzzy;
pub mod gtfs_rt;
pub mod headsigns;
pub mod render;
pub mod stations;
pub mod term;
pub mod time;
