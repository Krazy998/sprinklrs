//! Core irrigation domain models, scheduling engine, solar sunrise/sunset math,
//! safety fuses, Open-Meteo weather engine, and SQLite (WAL) persistence.

pub mod model;
pub mod safety;
pub mod scheduler;
pub mod solar;
pub mod storage;
pub mod weather;
