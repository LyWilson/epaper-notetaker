//! Everything the note taker does, without any window. The Tauri app is a thin shell over this.
pub mod audio;
pub mod ble;
pub mod config;
pub mod device;
pub mod models;
pub mod note;
pub mod service;
pub mod store;
pub mod summarize;
pub mod transcribe;
