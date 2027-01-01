//! An agent looks at the screen (spec 126, the first part of phase 5): a session the user agreed
//! to, pictures of the screen for the model, and a stop. Nothing here sends pointer or keyboard
//! input.

pub mod executor;
pub mod session;
pub mod tauri;

#[cfg(test)]
mod tests;
