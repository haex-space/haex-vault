//! Components for the tests of the backend (spec 110), written as WebAssembly text.
//!
//! Every fixture is a component of the world `haex:backend@0.1.0` (`world.wit`): it imports
//! `host.call` and exports `handle`. Layout, all in one memory that a small `libc` core module
//! owns together with a bump `realloc`:
//!
//! - `0..2048`: scratch. `512` is the return area of `handle` and `560` is the return area the
//!   host writes `host.call`'s answer into; both hold `{u8 tag at 0, i32 ptr at 4, i32 len at 8}`
//!   (the canonical ABI of `result<string, string>`; tag 0 is `ok`, 1 is `err`). `600` holds one
//!   byte for `counter`.
//! - from `2048`: the fixed strings of a fixture, one data segment each.
//! - from `65536`: the bump allocator.
//!
//! `handle` takes `(ptr, len)` of the invocation text and returns a pointer to a return area.
//! `host.call` lowers to `(method ptr, len, params ptr, len, return area)`.

use std::sync::{Arc, Mutex};

use super::caller::HostBridge;

/// A bridge that records what the guest asked and answers with a fixed value.
pub(crate) struct Recording {
    pub calls: Arc<Mutex<Vec<(String, String)>>>,
    pub answer: Result<String, String>,
}

impl HostBridge for Recording {
    fn call(&mut self, method: &str, params: &str) -> Result<String, String> {
        self.calls
            .lock()
            .expect("lock")
            .push((method.to_owned(), params.to_owned()));
        self.answer.clone()
    }
}

/// What a fixture's `handle` does.
type FixtureBody<'a> = dyn Fn(&[(i32, i32)]) -> String + 'a;

struct Fixture<'a> {
    /// Strings the body refers to by index: the data segments, in this order.
    strings: &'a [&'a str],
    /// Core WebAssembly text of the body of `handle`, given the `(offset, len)` of every string.
    body: Box<FixtureBody<'a>>,
}

const HANDLE_AREA: i32 = 512;
const HOST_AREA: i32 = 560;
const COUNTER_BYTE: i32 = 600;
const STRINGS_AT: i32 = 2048;

fn hex_escape(text: &str) -> String {
    text.bytes().map(|byte| format!("\\{byte:02x}")).collect()
}

impl Fixture<'_> {
    fn build(&self) -> Vec<u8> {
        let mut at = STRINGS_AT;
        let mut placed = Vec::new();
        let mut data = String::new();
        for text in self.strings {
            let len = text.len() as i32;
            data.push_str(&format!(
                "(data (i32.const {at}) \"{}\")\n",
                hex_escape(text)
            ));
            placed.push((at, len));
            at += len;
        }
        let body = (self.body)(&placed);
        let text = format!(
            r#"(component
  (import "haex:backend/host@0.1.0" (instance $host
    (export "call" (func (param "method" string) (param "params" string) (result (result string (error string)))))))
  (core module $libc
    (memory (export "memory") 17)
    (global $bump (mut i32) (i32.const 65536))
    (func (export "realloc") (param $old i32) (param $old_size i32) (param $align i32) (param $size i32) (result i32)
      (local $ptr i32)
      (local.set $ptr
        (i32.and
          (i32.add (global.get $bump) (i32.sub (local.get $align) (i32.const 1)))
          (i32.xor (i32.sub (local.get $align) (i32.const 1)) (i32.const -1))))
      (global.set $bump (i32.add (local.get $ptr) (local.get $size)))
      (local.get $ptr)))
  (core instance $libc (instantiate $libc))
  (core func $call (canon lower (func $host "call")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core instance $imports (export "call" (func $call)))
  (core module $main
    (import "libc" "memory" (memory 1))
    (import "host" "call" (func $call (param i32 i32 i32 i32 i32)))
    {data}
    (global $n (mut i32) (i32.const 0))
    (func (export "handle") (param $ptr i32) (param $len i32) (result i32)
      {body}))
  (core instance $main (instantiate $main
    (with "libc" (instance $libc))
    (with "host" (instance $imports))))
  (func $handle (param "invocation" string) (result (result string (error string)))
    (canon lift (core func $main "handle")
      (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (export "handle" (func $handle)))"#
        );
        wat::parse_str(&text).expect("a fixture is valid component text")
    }
}

/// `(i32.store8 tag) (i32.store ptr) (i32.store len)` into the return area of `handle`, then the
/// area's address.
fn answer(tag: i32, ptr: &str, len: &str) -> String {
    format!(
        "(i32.store8 (i32.const {HANDLE_AREA}) (i32.const {tag}))
         (i32.store (i32.const {}) {ptr})
         (i32.store (i32.const {}) {len})
         (i32.const {HANDLE_AREA})",
        HANDLE_AREA + 4,
        HANDLE_AREA + 8
    )
}

/// Returns the invocation text as the result.
pub fn echo() -> Vec<u8> {
    Fixture {
        strings: &[],
        body: Box::new(|_| answer(0, "(local.get $ptr)", "(local.get $len)")),
    }
    .build()
}

/// Counts its calls in a global and returns the count, as one digit of JSON, after incrementing.
/// A fresh instance per call makes it return 1 every time; an instance that lived on would not.
pub fn counter() -> Vec<u8> {
    Fixture {
        strings: &[],
        body: Box::new(|_| {
            format!(
                "(global.set $n (i32.add (global.get $n) (i32.const 1)))
                 (i32.store8 (i32.const {COUNTER_BYTE}) (i32.add (i32.const 48) (global.get $n)))
                 {}",
                answer(0, &format!("(i32.const {COUNTER_BYTE})"), "(i32.const 1)")
            )
        }),
    }
    .build()
}

/// Never returns.
pub fn forever() -> Vec<u8> {
    Fixture {
        strings: &[],
        body: Box::new(|_| format!("(loop $l (br $l)) (i32.const {HANDLE_AREA})")),
    }
    .build()
}

/// Grows its memory by 16 pages until growth is refused, then traps.
pub fn grow() -> Vec<u8> {
    Fixture {
        strings: &[],
        body: Box::new(|_| {
            format!(
                "(loop $l
                   (if (i32.eq (memory.grow (i32.const 16)) (i32.const -1)) (then unreachable))
                   (br $l))
                 (i32.const {HANDLE_AREA})"
            )
        }),
    }
    .build()
}

/// Returns `err` with this message.
pub fn returns_err(message: &str) -> Vec<u8> {
    returns(1, message)
}

/// Returns `ok` with this text, which need not be JSON.
pub fn returns_text(text: &str) -> Vec<u8> {
    returns(0, text)
}

fn returns(tag: i32, text: &str) -> Vec<u8> {
    Fixture {
        strings: &[text],
        body: Box::new(move |s| {
            answer(
                tag,
                &format!("(i32.const {})", s[0].0),
                &format!("(i32.const {})", s[0].1),
            )
        }),
    }
    .build()
}

/// Traps at once.
pub fn traps() -> Vec<u8> {
    Fixture {
        strings: &[],
        body: Box::new(|_| "unreachable".to_owned()),
    }
    .build()
}

fn call_text(method: (i32, i32), params: (i32, i32)) -> String {
    format!(
        "(call $call (i32.const {}) (i32.const {}) (i32.const {}) (i32.const {}) (i32.const {HOST_AREA}))",
        method.0, method.1, params.0, params.1
    )
}

/// Calls `host.call` with these fixed strings and returns the host's answer as its own: `ok`
/// with the result, or `err` with the error text.
pub fn calls_host(method: &str, params: &str) -> Vec<u8> {
    Fixture {
        strings: &[method, params],
        body: Box::new(|s| format!("{} (i32.const {HOST_AREA})", call_text(s[0], s[1]))),
    }
    .build()
}

/// Calls `host.call` twice, in this order, and returns the answer of the second call.
pub fn calls_host_twice(first: (&str, &str), second: (&str, &str)) -> Vec<u8> {
    Fixture {
        strings: &[first.0, first.1, second.0, second.1],
        body: Box::new(|s| {
            format!(
                "{} {} (i32.const {HOST_AREA})",
                call_text(s[0], s[1]),
                call_text(s[2], s[3])
            )
        }),
    }
    .build()
}

/// Calls `host.call` with these fixed strings in an endless loop.
pub fn calls_host_in_loop(method: &str, params: &str) -> Vec<u8> {
    Fixture {
        strings: &[method, params],
        body: Box::new(|s| {
            format!(
                "(loop $l {} (br $l)) (i32.const {HOST_AREA})",
                call_text(s[0], s[1])
            )
        }),
    }
    .build()
}

#[cfg(test)]
#[path = "fixtures_tests.rs"]
mod tests;
