//! Desktop control for agents: seeing the screen and operating pointer and keyboard (spec 126).
//!
//! So far only the gate, which keeps what an agent clicks in haex-vault's window away from
//! everything that only the user may decide.

pub mod gate;
mod gate_lists;
