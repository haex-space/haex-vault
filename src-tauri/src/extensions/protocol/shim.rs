//! The frame shim (contracts/bridge.md §Rahmen-Shim): a small inline script haex-vault puts into every
//! HTML document of an extension, right after `<head>`, so it runs before the extension's own
//! scripts. It talks to haex-vault over its own port and reports navigation, title, close guards,
//! `window.close()`, haex-vault's shortcuts and clicks into the frame.
//!
//! WebKitGTK fires `load` on the frame element for a fragment navigation inside the frame, so
//! haex-vault cannot take every `load` for a new document. The shim answers each init with
//! `hello { fresh }`: `fresh` only on the first init of its document, and only then haex-vault hands
//! the SDK a new port.
//!
//! The shim runs in the extension's realm, so every message it sends can be forged by the
//! extension; haex-vault applies them only to the extension's own tab (bridge.md). Shortcuts arrive as
//! fields (`code`, `ctrl`, `alt`, `shift`, `meta`) that haex-vault derives from its own chords, so the
//! shim compares fields and holds no copy of the chord rules (`src/lib/wm/keybindings.ts`).
//!
//! ponytail: attention ("the tab wants attention") has no web equivalent the shim could observe;
//! extensions ask for it through the SDK (`extension_tab_attention`), not through the shim.

/// The shim script, without the surrounding `<script>` tags. Its SHA-256 goes into the CSP.
pub const SHIM: &str = r#"(() => {
  'use strict';
  if (window.top === window) return;
  const host = window.parent;
  const listen = window.addEventListener.bind(window);
  const unlisten = window.removeEventListener.bind(window);
  let port = null;
  let shortcuts = [];
  const send = (message) => { if (port) port.postMessage(message); };

  const where = () => {
    const hash = window.location.hash.replace(/^#/, '');
    const q = hash.indexOf('?');
    return { path: (q < 0 ? hash : hash.slice(0, q)) || '/', query: q < 0 ? '' : hash.slice(q + 1) };
  };
  let lastNav = null;
  let replaceNext = false;
  const reportNav = () => {
    const { path, query } = where();
    const key = path + '?' + query;
    if (key === lastNav) { replaceNext = false; return; }
    lastNav = key;
    send({ type: 'nav', path, query, replace: replaceNext });
    replaceNext = false;
  };
  const push = history.pushState.bind(history);
  const replace = history.replaceState.bind(history);
  history.pushState = function (...args) { const r = push(...args); reportNav(); return r; };
  history.replaceState = function (...args) { replaceNext = true; const r = replace(...args); reportNav(); return r; };
  listen('hashchange', reportNav);
  listen('popstate', reportNav);

  let lastTitle = null;
  const reportTitle = () => {
    const text = String(document.title || '').slice(0, 200);
    if (text === lastTitle) return;
    lastTitle = text;
    send({ type: 'title', text });
  };
  // The document, not its root element: as an init script (development page) the shim can run
  // before the parser created `<html>` (WebView2, Android), and `observe(null)` would throw.
  new MutationObserver(reportTitle).observe(document, {
    subtree: true, childList: true, characterData: true,
  });

  // A close guard is a `beforeunload` listener that asks to stop the unload, not any listener:
  // development tooling (Vite's client) listens to `beforeunload` for its own bookkeeping and
  // never objects. haex-vault's close check is synchronous, so the shim answers ahead of time: it
  // dispatches a cancelable `beforeunload` to the frame's own listeners and reports whether one
  // objected (preventDefault, a string `returnValue`, or a handler return value), as a browser
  // would before it unloads. Listener registration changes are reported immediately; later changes
  // inside the frame and listeners that change their answer are refreshed on a timer.
  const guards = new Set();
  let propertyGuard = null;
  let lastGuard = null;
  let probing = false;
  let probeTimer = null;
  let pollTimer = null;
  const objects = () => {
    let objected = false;
    const event = new Event('beforeunload', { cancelable: true });
    Object.defineProperty(event, 'returnValue', {
      configurable: true,
      get: () => (objected ? 'x' : ''),
      set: (value) => { if (value !== '' && value !== true) objected = true; },
    });
    probing = true;
    try {
      window.dispatchEvent(event);
      if (typeof propertyGuard === 'function') {
        const result = propertyGuard.call(window, event);
        if (result !== undefined && result !== null) objected = true;
      }
    } catch (_) {
      objected = true;
    } finally {
      probing = false;
    }
    return objected || event.defaultPrevented;
  };
  const reportGuard = () => {
    if (probing) return;
    const listening = guards.size > 0 || typeof propertyGuard === 'function';
    const active = listening && objects();
    if (listening && pollTimer === null) pollTimer = setInterval(reportGuard, 1000);
    if (!listening && pollTimer !== null) { clearInterval(pollTimer); pollTimer = null; }
    if (active === lastGuard) return;
    lastGuard = active;
    send({ type: 'closeGuard', active });
  };
  const probeSoon = () => {
    if (probing || probeTimer !== null) return;
    probeTimer = setTimeout(() => { probeTimer = null; reportGuard(); }, 50);
  };
  window.addEventListener = function (type, listener, options) {
    const added = listen(type, listener, options);
    if (type === 'beforeunload' && listener) { guards.add(listener); reportGuard(); }
    return added;
  };
  window.removeEventListener = function (type, listener, options) {
    const removed = unlisten(type, listener, options);
    if (type === 'beforeunload') { guards.delete(listener); reportGuard(); }
    return removed;
  };
  Object.defineProperty(window, 'onbeforeunload', {
    configurable: true,
    get: () => propertyGuard,
    set: (value) => { propertyGuard = value; reportGuard(); },
  });
  for (const type of ['input', 'change', 'keyup', 'pointerup', 'visibilitychange']) {
    listen(type, probeSoon, true);
  }
  window.close = () => send({ type: 'close' });

  listen('keydown', (event) => {
    const hit = shortcuts.find((s) => s.code === event.code && s.ctrl === event.ctrlKey
      && s.alt === event.altKey && s.shift === event.shiftKey && s.meta === event.metaKey);
    if (!hit) return;
    event.preventDefault();
    event.stopPropagation();
    send({ type: 'shortcut', id: hit.id });
  }, true);

  // A click inside the frame never reaches haex-vault's own document, so the window around the frame
  // could not come to the front; the shim says so, haex-vault raises the window.
  listen('pointerdown', () => send({ type: 'focus' }), true);

  const readShortcuts = (list) => (Array.isArray(list) ? list : []).filter((s) => s
    && typeof s.id === 'string' && typeof s.code === 'string' && typeof s.ctrl === 'boolean'
    && typeof s.alt === 'boolean' && typeof s.shift === 'boolean' && typeof s.meta === 'boolean');

  // While haex-vault operates one of its dialogs by controller, the extension must not react to the
  // same presses (spec 131 FR-004). Only code in the frame can do that: a frame reads the pads
  // whether or not it has the focus. The pads stay connected. `getGamepads` hands out copies, and
  // the pad of a connection event reads its state anew each time, so no pad object kept from before
  // tells what is pressed. After the dialog they stay at rest until every button is up, so the
  // press that answered it never arrives. A new document of the extension's frame rests until
  // haex-vault says whether a dialog is open. A frame inside it (development pages only) hears
  // it from the frame around it, asks for it when it loads, and rests only once it was told.
  const readPads = typeof navigator.getGamepads === 'function'
    ? navigator.getGamepads.bind(navigator) : null;
  let padsHeld = window.parent === window.top;
  let padsDraining = false;
  const atRest = () => {
    if (padsDraining && !Array.from(readPads())
      .some((pad) => pad && pad.buttons.some((b) => b.pressed))) padsDraining = false;
    return padsHeld || padsDraining;
  };
  const copyPad = (pad, rest) => pad && {
    id: pad.id,
    index: pad.index,
    mapping: pad.mapping,
    connected: pad.connected,
    timestamp: pad.timestamp,
    vibrationActuator: pad.vibrationActuator,
    axes: Array.from(pad.axes, (value) => (rest ? 0 : value)),
    buttons: Array.from(pad.buttons, (b) => (rest
      ? { pressed: false, touched: false, value: 0 }
      : { pressed: b.pressed, touched: b.touched, value: b.value })),
  };
  if (readPads) {
    Object.defineProperty(navigator, 'getGamepads', {
      configurable: true,
      writable: true,
      value: () => {
        const rest = atRest();
        return Array.from(readPads(), (pad) => copyPad(pad, rest));
      },
    });
    // How often the pad at an index went away: a later pad at that index is another one.
    const gone = [];
    // The pad of a connection event, as live as the browser's own object, but never past the rest.
    const viewOf = (first, since) => {
      const now = () => {
        const pad = (gone[first.index] || 0) === since && Array.from(readPads())[first.index];
        return pad && pad.id === first.id
          ? copyPad(pad, atRest())
          : { ...copyPad(first, true), connected: false };
      };
      const view = { id: first.id, index: first.index, mapping: first.mapping };
      for (const name of ['connected', 'timestamp', 'vibrationActuator', 'axes', 'buttons']) {
        Object.defineProperty(view, name, { enumerable: true, get: () => now()[name] });
      }
      return view;
    };
    for (const type of ['gamepadconnected', 'gamepaddisconnected']) {
      listen(type, (event) => {
        const first = event.gamepad;
        if (!first) return;
        const since = gone[first.index] || 0;
        if (type === 'gamepaddisconnected') gone[first.index] = since + 1;
        const view = viewOf(first, since);
        Object.defineProperty(event, 'gamepad', { configurable: true, get: () => view });
      }, true);
    }
  }

  const HELD = 'haex:frame:held';
  const ASK_HELD = 'haex:frame:held?';
  const inner = () => Array.from({ length: window.length || 0 }, (_, i) => window[i]);
  // What the buttons mean in menus: the person sets it in haex-vault, `@haex-space/ui` reads it here.
  let scheme = null;
  const setScheme = (next) => {
    if (!next || typeof next !== 'object') return;
    scheme = Object.freeze({ ...next });
    window.haexController = Object.freeze({ scheme });
    window.dispatchEvent(new Event('haexcontrollerchange'));
    for (const child of inner()) tell(child, padsHeld);
  };
  const tell = (child, held) => child.postMessage(
    scheme ? { type: HELD, held, scheme } : { type: HELD, held }, '*');
  const setHeld = (held) => {
    if (padsHeld && !held) padsDraining = true;
    padsHeld = held;
    // Nothing to wait for when no button is down now.
    if (readPads) atRest();
    for (const child of inner()) tell(child, held);
  };

  const onHost = (event) => {
    const data = event.data || {};
    if (data.type === 'navigate' && typeof data.path === 'string') {
      const query = typeof data.query === 'string' ? data.query : '';
      lastNav = data.path + '?' + query;
      window.location.hash = '#' + data.path + (query ? '?' + query : '');
    } else if (data.type === 'controller' && typeof data.held === 'boolean') {
      setHeld(data.held);
      setScheme(data.scheme);
    } else if (data.type === 'shortcuts') {
      shortcuts = readShortcuts(data.list);
    }
  };
  listen('message', (event) => {
    const data = event.data;
    if (data && data.type === ASK_HELD && inner().includes(event.source)) {
      // One that loads while the buttons are still draining has to drain as well.
      if (padsDraining) tell(event.source, true);
      tell(event.source, padsHeld);
      return;
    }
    if (event.source !== host) return;
    if (data && data.type === HELD && typeof data.held === 'boolean'
      && window.parent !== window.top) {
      setHeld(data.held);
      setScheme(data.scheme);
      return;
    }
    if (!data || data.type !== 'haex:frame:init' || !event.ports || !event.ports[0]) return;
    const fresh = port === null;
    if (port) port.close();
    port = event.ports[0];
    port.onmessage = onHost;
    shortcuts = readShortcuts(data.shortcuts);
    lastNav = null;
    lastTitle = null;
    lastGuard = null;
    send({ type: 'hello', fresh });
    reportNav();
    reportTitle();
    reportGuard();
  });
  if (window.parent !== window.top) host.postMessage({ type: ASK_HELD }, '*');
})();"#;

/// The shim for the page of a development version (US12, research R16 addendum): haex-vault does not
/// serve that page, so its main window runs the same shim as an init script in every frame. It
/// acts only in a frame on a development server's address (`dev::server_url`), the frames
/// developer mode allows; a frame haex-vault serves has another address and gets the shim injected.
/// A sandboxed frame's origin is opaque, so the guard reads protocol and host of its URL.
pub fn dev_init_script() -> String {
    let elsewhere = crate::extensions::dev::LOOPBACK
        .map(|host| format!("at.hostname !== '{host}'"))
        .join(" && ");
    format!(
        "(() => {{ const at = window.location; \
         if (at.protocol !== 'http:' || ({elsewhere})) return; {SHIM} }})();"
    )
}

/// Index of `needle` in `haystack` at or after `from`, ignoring ASCII case.
pub(crate) fn find_ascii_case_insensitive(
    haystack: &str,
    needle: &str,
    from: usize,
) -> Option<usize> {
    let hay = haystack.as_bytes();
    let needle = needle.as_bytes();
    (from..=hay.len().checked_sub(needle.len())?)
        .find(|&i| hay[i..i + needle.len()].eq_ignore_ascii_case(needle))
}

/// End of the start tag that begins at `start` (the index after its `>`), skipping quoted
/// attribute values.
pub(crate) fn tag_end(html: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    for (i, c) in html[start..].char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(start + i + 1),
            _ => {}
        }
    }
    None
}

/// Puts the shim into an HTML document: right after the `<head>` start tag, else after `<html>`,
/// else at the very beginning.
pub fn inject(html: &str) -> String {
    let script = format!("<script>{SHIM}</script>");
    let after = ["<head", "<html"].iter().find_map(|tag| {
        let at = find_ascii_case_insensitive(html, tag, 0)?;
        let next = html.as_bytes().get(at + tag.len())?;
        (next.is_ascii_whitespace() || *next == b'>')
            .then(|| tag_end(html, at))
            .flatten()
    });
    let at = after.unwrap_or(0);
    format!("{}{script}{}", &html[..at], &html[at..])
}

#[cfg(test)]
#[path = "shim_tests.rs"]
mod tests;
