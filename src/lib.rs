//! Internals of the `subway` command-line tool: NYC Subway arrivals and service alerts.
//!
//! This library exists to support the `subway` binary and its tests. It is not a
//! stable API: anything here may change in any release. If you want to build on MTA
//! data from Rust, depend on a GTFS-realtime crate directly instead.
//!
//! For how the modules fit together, and the subway terms they use, see
//! [ARCHITECTURE.md](https://github.com/ghaliomar/subway-cli/blob/main/ARCHITECTURE.md).

// The `test-hooks` feature lets environment variables replace the MTA's feeds and the
// clock, for the binary's own tests (`commands::source`). A release binary must never
// have it, so an optimized build with it is refused.
#[cfg(all(feature = "test-hooks", not(debug_assertions)))]
compile_error!("the `test-hooks` feature is for tests only; don't enable it in release builds");

pub mod alerts;
pub mod arrivals;
pub mod bell;
pub mod cli;
pub mod commands;
pub mod config;
pub mod direction;
pub mod feeds;
pub mod fuzzy;
pub mod gtfs_rt;
pub mod headsigns;
pub mod json;
pub mod render;
pub mod stations;
pub mod term;
pub mod time;
pub mod trips;
