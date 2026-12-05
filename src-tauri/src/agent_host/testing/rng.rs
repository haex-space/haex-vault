//! A small seeded generator for the randomised runs (research R11). No new crate. The same seed
//! gives the same run, and a failing run prints its seed.

pub(crate) const SEED_VAR: &str = "AGENT_HOST_SEED";

/// SplitMix64: a few lines, a known sequence, and good enough for choosing faults.
pub(crate) struct Rng {
    state: u64,
    seed: u64,
}

/// The seed named by the variable's value, or `default` when it is not set. A value that is not a
/// number stops the run: ignoring it would run another seed than the one asked for.
pub(crate) fn parse_seed(var: Option<&str>, default: u64) -> u64 {
    match var {
        None => default,
        Some(text) => text
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("{SEED_VAR} must be a number, got {text:?}")),
    }
}

pub(crate) fn failure_message(seed: u64) -> String {
    format!("the run failed; repeat it with {SEED_VAR}={seed}")
}

/// Prints how to repeat the run when the test that holds it fails.
pub(crate) struct SeedGuard(u64);

impl Drop for SeedGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("{}", failure_message(self.0));
        }
    }
}

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed, seed }
    }

    /// The seed of `AGENT_HOST_SEED` when it is set, else `default`.
    pub(crate) fn from_env_or(default: u64) -> Self {
        let seed = match std::env::var(SEED_VAR) {
            Ok(text) => parse_seed(Some(&text), default),
            Err(std::env::VarError::NotPresent) => default,
            Err(std::env::VarError::NotUnicode(_)) => {
                panic!("{SEED_VAR} must be valid Unicode")
            }
        };
        Self::new(seed)
    }

    pub(crate) fn seed(&self) -> u64 {
        self.seed
    }

    /// Hold the guard for the length of a test: it names the seed if the test fails.
    pub(crate) fn guard(&self) -> SeedGuard {
        SeedGuard(self.seed)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number from 0 up to, not including, `n`. The bias for an `n` that does not divide 2^64
    /// is far below what a fault rate can show.
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "below(0)");
        self.next_u64() % n
    }

    /// True with a probability of `per_mille` in a thousand.
    pub(crate) fn chance_per_mille(&mut self, per_mille: u32) -> bool {
        self.below(1_000) < u64::from(per_mille)
    }
}

#[cfg(test)]
#[path = "rng_tests.rs"]
mod tests;
