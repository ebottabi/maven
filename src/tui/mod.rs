//! Terminal User Interface (Ratatui) for Maven Runtime.
//!
//! Full-screen TUI with discrete regions: toolbar, chat viewport,
//! input area, and status bar. Communicates with the agent loop
//! via typed channels (see `events.rs`).

pub mod events;
