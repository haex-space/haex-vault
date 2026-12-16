//! Duplicate contacts in the address book (spec 119): finding them, and merging them into one.
//! The comparison is the one of the first run with a phone (spec 051 research R8), shared in
//! [`keys`].

pub mod groups;
pub mod kept_apart;
pub mod keys;
pub mod merge;
pub mod pass;
pub mod trigger;

#[cfg(test)]
#[path = "converge_tests.rs"]
mod converge_tests;

#[cfg(test)]
#[path = "phone_tests.rs"]
mod phone_tests;
