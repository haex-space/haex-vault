//! The wasmtime engine of extension backends (spec 110, research R1, R4).
//!
//! One `Engine` per process, created on first use (FR-022). A ticker thread advances its epoch
//! every [`EPOCH_TICK`], which is how a wall clock reaches a guest that never calls the host.
//! A component is compiled once and kept in memory under the SHA-256 of its bytes; nothing is
//! written to disk, because loading precompiled code back (`Component::deserialize`) is unsafe
//! and the bundle's hash check is on the portable bytes.
//!
//! The world is `world.wit`. The host side is linked by name (`haex:backend/host@0.1.0`,
//! function `call`) and the export `handle` is checked against its type when a component is
//! prepared, so a component that does not fit the world is refused at install and not at the
//! first call.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sha2::{Digest, Sha256};
use wasmtime::component::types::{ComponentItem, Type};
use wasmtime::component::{Component, InstancePre, Linker};
use wasmtime::{Config, Engine, StoreContextMut, Trap};

use super::caller::Caller;
use super::limits::QueueBounds;
use super::scheduler::Scheduler;
use crate::locks::lock_or_recover;
use uuid::Uuid;

/// How often the engine's epoch advances. A deadline is counted in these ticks, so a wall clock
/// is exact to about this.
pub const EPOCH_TICK: Duration = Duration::from_millis(10);

/// The interface name and function the world imports.
pub const HOST_INTERFACE: &str = "haex:backend/host@0.1.0";

/// SHA-256 of a component's bytes.
pub type ComponentHash = [u8; 32];

/// Why a component was not accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrepareError {
    /// The bytes are not a component.
    Invalid,
    /// It is a component, but it does not have the shape of the world: no `handle`, a `handle` of
    /// another type, or an import the world does not provide.
    DoesNotFit,
}

/// A component that is compiled and linked, ready to be instantiated once per invocation.
pub struct Prepared {
    pub hash: ComponentHash,
    /// The size of the bytes it was compiled from.
    pub len: usize,
    pub engine: Engine,
    pub pre: InstancePre<Caller>,
}

pub struct BackendRuntime {
    engine: Engine,
    cache: Mutex<HashMap<ComponentHash, Arc<Prepared>>>,
    /// Which compiled components an extension's calls loaded, so that an update, a disable or a
    /// removal can forget them (research R8).
    owners: Mutex<HashMap<Uuid, HashSet<ComponentHash>>>,
    scheduler: Scheduler,
    compiled: AtomicUsize,
    ticks: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    ticker: Option<JoinHandle<()>>,
    queue: QueueBounds,
}

impl BackendRuntime {
    pub fn new(queue: QueueBounds) -> Self {
        let engine = new_engine();
        let ticks = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let ticker = {
            let (engine, ticks, stop) = (engine.clone(), ticks.clone(), stop.clone());
            std::thread::Builder::new()
                .name("backend-epoch".to_owned())
                .spawn(move || {
                    while !stop.load(Ordering::Acquire) {
                        std::thread::sleep(EPOCH_TICK);
                        engine.increment_epoch();
                        ticks.fetch_add(1, Ordering::Release);
                    }
                })
                .expect("the epoch ticker thread starts")
        };
        Self {
            engine,
            cache: Mutex::new(HashMap::new()),
            owners: Mutex::new(HashMap::new()),
            scheduler: Scheduler::new(queue),
            compiled: AtomicUsize::new(0),
            ticks,
            stop,
            ticker: Some(ticker),
            queue,
        }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn queue_bounds(&self) -> QueueBounds {
        self.queue
    }

    pub fn scheduler(&self) -> &Scheduler {
        &self.scheduler
    }

    /// How many ticks the epoch has advanced; for tests.
    pub fn epoch_ticks(&self) -> u64 {
        self.ticks.load(Ordering::Acquire)
    }

    /// How many components were compiled, not counting cache hits; for tests.
    pub fn compiled_count(&self) -> usize {
        self.compiled.load(Ordering::Acquire)
    }

    pub fn hash_of(bytes: &[u8]) -> ComponentHash {
        Sha256::digest(bytes).into()
    }

    /// Compile and link a component, or return the one compiled before from the same bytes.
    pub fn prepare(&self, bytes: &[u8]) -> Result<Arc<Prepared>, PrepareError> {
        let hash = Self::hash_of(bytes);
        if let Some(prepared) = lock_or_recover(&self.cache).get(&hash).cloned() {
            return Ok(prepared);
        }
        // Compilation can take a while. Do not keep the shared cache lock while compiling: a
        // cold component for one extension must not make cache hits of other extensions wait.
        let pre = compile(&self.engine, bytes, &self.compiled)?;
        let prepared = Arc::new(Prepared {
            hash,
            len: bytes.len(),
            engine: self.engine.clone(),
            pre,
        });
        let mut cache = lock_or_recover(&self.cache);
        Ok(cache.entry(hash).or_insert(prepared).clone())
    }

    /// [`BackendRuntime::prepare`] for the calls of `extension`, remembered under it.
    pub fn prepare_for(
        &self,
        extension: Uuid,
        bytes: &[u8],
    ) -> Result<Arc<Prepared>, PrepareError> {
        let prepared = self.prepare(bytes)?;
        let mut owners = lock_or_recover(&self.owners);
        let prepared = self.keep(prepared);
        owners.entry(extension).or_default().insert(prepared.hash);
        Ok(prepared)
    }

    /// [`BackendRuntime::prepare_for`] for a development version, which is rebuilt often: the
    /// components of its earlier builds are dropped.
    pub fn prepare_latest(
        &self,
        extension: Uuid,
        bytes: &[u8],
    ) -> Result<Arc<Prepared>, PrepareError> {
        let prepared = self.prepare(bytes)?;
        // Held over all three steps: two calls of one rebuild must not evict each other's choice.
        let mut owners = lock_or_recover(&self.owners);
        let prepared = self.keep(prepared);
        let earlier = owners
            .insert(extension, HashSet::from([prepared.hash]))
            .unwrap_or_default();
        self.evict_unowned(&owners, earlier);
        Ok(prepared)
    }

    /// Put `prepared` back if it was evicted since it was compiled. Call with `owners` locked;
    /// the lock order is `owners`, then `cache`.
    fn keep(&self, prepared: Arc<Prepared>) -> Arc<Prepared> {
        lock_or_recover(&self.cache)
            .entry(prepared.hash)
            .or_insert(prepared)
            .clone()
    }

    /// Drop those of `hashes` that no extension uses; the same bytes may serve several.
    fn evict_unowned(
        &self,
        owners: &HashMap<Uuid, HashSet<ComponentHash>>,
        hashes: HashSet<ComponentHash>,
    ) {
        for hash in hashes {
            if !owners.values().any(|used| used.contains(&hash)) {
                self.forget(&hash);
            }
        }
    }

    /// The component compiled before from bytes whose SHA-256 is `hex`, remembered under
    /// `extension` like [`BackendRuntime::prepare_for`]; the stored bytes are not read again. An
    /// entry exists only for bytes that hashed to its key when it was compiled, so stored bytes
    /// that changed since cannot reach it; a change is seen when the entry is made again (an
    /// update, a disable or a removal drops it, and so does a process start).
    pub fn cached_for(&self, extension: Uuid, hex: &str) -> Option<Arc<Prepared>> {
        let hash = hash_from_hex(hex)?;
        let mut owners = lock_or_recover(&self.owners);
        let prepared = lock_or_recover(&self.cache).get(&hash).cloned()?;
        owners.entry(extension).or_default().insert(hash);
        Some(prepared)
    }

    /// Drop every component the calls of `extension` loaded and no other extension uses.
    pub fn forget_extension(&self, extension: Uuid) {
        let mut owners = lock_or_recover(&self.owners);
        let hashes = owners.remove(&extension).unwrap_or_default();
        self.evict_unowned(&owners, hashes);
    }

    /// Drop a compiled component from the cache (an update, a disable or a removal).
    pub fn forget(&self, hash: &ComponentHash) {
        lock_or_recover(&self.cache).remove(hash);
    }
}

/// The hash a lower-case hex string of 64 digits spells.
fn hash_from_hex(hex: &str) -> Option<ComponentHash> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut hash = [0u8; 32];
    for (byte, pair) in hash.iter_mut().zip(hex.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(hash)
}

/// The engine of backends: component model, fuel and epoch interruption on, nothing else that a
/// backend does not need.
fn new_engine() -> Engine {
    let mut config = Config::new();
    config
        .consume_fuel(true)
        .epoch_interruption(true)
        .wasm_component_model(true)
        .wasm_memory64(false);
    Engine::new(&config).expect("wasmtime accepts this configuration")
}

/// The host side of the world: one function, `host.call`, which hands the call to the store's
/// bridge. Anything else a component imports is not linked, so `instantiate_pre` refuses it.
fn linker(engine: &Engine) -> Result<Linker<Caller>, PrepareError> {
    let mut linker: Linker<Caller> = Linker::new(engine);
    linker
        .instance(HOST_INTERFACE)
        .and_then(|mut host| host.func_wrap("call", host_call))
        .map_err(|_| PrepareError::DoesNotFit)?;
    Ok(linker)
}

/// Compile `bytes`, check that it has the shape of the world and link it. `compiled` counts the
/// components that were compiled.
fn compile(
    engine: &Engine,
    bytes: &[u8],
    compiled: &AtomicUsize,
) -> Result<InstancePre<Caller>, PrepareError> {
    let component = Component::new(engine, bytes).map_err(|_| PrepareError::Invalid)?;
    compiled.fetch_add(1, Ordering::AcqRel);
    check_handle(engine, &component)?;
    linker(engine)?
        .instantiate_pre(&component)
        .map_err(|_| PrepareError::DoesNotFit)
}

/// Whether `bytes` is a component of the world, for the check at install: nothing is kept, no
/// thread is started and no runtime of the host is needed.
pub fn validate(bytes: &[u8]) -> Result<(), PrepareError> {
    compile(&new_engine(), bytes, &AtomicUsize::new(0)).map(|_| ())
}

/// `host.call`: charge fuel for the call, hand it to the store's bridge, remember a denial or a
/// prompt and end the invocation when its wall clock ran out during it. The fuel is charged first:
/// a call the guest cannot pay for is not dispatched, so it cannot commit a write and then trap.
fn host_call(
    mut store: StoreContextMut<'_, Caller>,
    (method, params): (String, String),
) -> wasmtime::Result<(Result<String, String>,)> {
    if store.data().clock.expired() {
        return Err(Trap::Interrupt.into());
    }
    let cost = store.data().host_call_fuel;
    let left = store.get_fuel()?;
    if left < cost {
        return Err(Trap::OutOfFuel.into());
    }
    store.set_fuel(left - cost)?;
    let result = store.data_mut().bridge.call(&method, &params);
    if let Err(error) = &result {
        store.data_mut().note_error(error);
    }
    if store.data().clock.expired() {
        return Err(Trap::Interrupt.into());
    }
    Ok((result,))
}

/// The export `handle` must be `func(string) -> result<string, string>`.
fn check_handle(engine: &Engine, component: &Component) -> Result<(), PrepareError> {
    let ty = component.component_type();
    let Some(export) = ty.get_export(engine, "handle") else {
        return Err(PrepareError::DoesNotFit);
    };
    let ComponentItem::ComponentFunc(func) = export.ty else {
        return Err(PrepareError::DoesNotFit);
    };
    let params: Vec<Type> = func.params().map(|(_, ty)| ty).collect();
    let results: Vec<Type> = func.results().collect();
    let string_params = matches!(params.as_slice(), [Type::String]);
    let result_of_strings = match results.as_slice() {
        [Type::Result(result)] => {
            matches!(result.ok(), Some(Type::String)) && matches!(result.err(), Some(Type::String))
        }
        _ => false,
    };
    if string_params && result_of_strings {
        Ok(())
    } else {
        Err(PrepareError::DoesNotFit)
    }
}

impl Drop for BackendRuntime {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(ticker) = self.ticker.take() {
            let _ = ticker.join();
        }
    }
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "runtime_ownership_tests.rs"]
mod ownership_tests;
