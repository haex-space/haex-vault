//! Model jobs of extensions (spec 055; the structured agent tasks of spec 047 are generalised
//! into them). An extension sends a job of one to four steps, each with an instruction, an input
//! and the format of its answer; haex-vault picks the models, checks what they answer and gives the
//! extension only a result that fits its format.
//!
//! The parts of a job (`job`, `schema`, `guard`, `effort`, `place`, `limits`), the errors
//! (`errors`), the registry of running jobs (`state`), the models a step may go to (`candidates`,
//! `model_source`, `local_slot`, `chat_slot`), the grants and consents the user gives (`grants`, `destinations`), the
//! preflight (`preflight`), the run (`runner`), what it writes to the log (`trace`) and the bridge
//! methods (`bridge`).

pub(crate) mod access;
pub(crate) mod bridge;
pub(crate) mod candidates;
#[cfg(feature = "llm-llamacpp")]
pub(crate) mod chat_slot;
pub(crate) mod delegate;
pub(crate) mod destinations;
pub(crate) mod effort;
mod errors;
pub(crate) mod grants;
mod guard;
mod job;
mod limits;
pub(crate) mod local_slot;
pub(crate) mod model_source;
mod place;
mod preflight;
pub(crate) mod replacement;
mod runner;
mod schema;
mod state;
#[cfg(test)]
pub(crate) mod test_support;
mod trace;

#[cfg(test)]
mod candidates_tests;
#[cfg(test)]
mod delegate_tests;
#[cfg(test)]
mod destinations_tests;
#[cfg(test)]
mod effort_tests;
#[cfg(test)]
mod errors_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod job_tests;
#[cfg(test)]
mod local_slot_tests;
#[cfg(test)]
mod model_source_tests;
#[cfg(test)]
mod place_tests;
#[cfg(test)]
mod runner_steps_tests;
#[cfg(test)]
mod runner_tests;
#[cfg(test)]
mod schema_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod trace_tests;

pub(crate) use job::Need;
pub(crate) use runner::{start_failure, stream_failure};
pub(crate) use state::{JobOwner, JobRegistry};
pub(crate) use trace::cut_off;
