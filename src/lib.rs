//! everythingwp finds out why a WordPress site is slow.
//!
//! Information moves one way: collectors write facts, checks read facts, reports read results.

pub mod app;
pub mod audit;
pub mod cause;
pub mod checks;
pub mod collect;
pub mod compare;
pub mod config;
pub mod custom;
pub mod design;
pub mod facts;
pub mod net;
pub mod private;
pub mod report;
pub mod secrets;
pub mod text;
