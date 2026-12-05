//! The wire form of the host protocol and the rules a receiver applies to it (contracts/protocol.md),
//! and the seams the core meets the outside through: the clock, the seal and the relay
//! (contracts/seams.md).

pub mod clock;
pub mod envelope;
pub mod limits;
pub mod relay;
pub mod seal;
pub mod sequence;
pub mod validity;
