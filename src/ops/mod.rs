//! Native session operations, invoked only after confirmation by the caller.
mod clipboard;
mod delete;
mod handoff;
mod launch;
mod program;

pub use clipboard::copy;
pub use delete::delete;
pub use handoff::{handoff, markdown};
pub use launch::{new_session, resume, send};
pub use program::executable;

#[cfg(test)]
mod tests;
