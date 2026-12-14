//! The window's data layer: the sentences, chips and lists, as values.
//!
//! Everything in here is pure and lives in the library rather than in the
//! window crate, because the window cannot be built or run on Linux. The rule
//! this project earned the hard way applies to each function: it starts at a
//! value the UI actually produces and ends at what the user reads, so a test
//! that passes here is a statement about the screen and not about a value the
//! test chose for itself.
//!
//! The window keeps its drawing in `src/ui/*`; these are the decisions behind
//! the drawing.

pub mod apps;
pub mod bar;
pub mod disc;
pub mod mark;
pub mod risk;
pub mod row;
pub mod seg;
pub mod servers;
pub mod state;
pub mod text;

pub use risk::Chip;
pub use state::{Action, Flags, Level, Phase, Status};
