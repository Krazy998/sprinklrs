//! Core irrigation domain models, scheduling engine, safety fuses, weather scaling,
//! and SQLite (WAL) persistence for `sprinklrs`.

pub mod model;
pub mod safety;
pub mod scheduler;
pub mod storage;
pub mod weather;
