// The rules of the host-listeners check (spec 123 FR-015, research R12): which files may bind a
// TCP listener themselves, and which lines of a file do.

// `TcpListener::bind(` in any path form: `TcpListener::bind`, `tokio::net::TcpListener::bind`,
// `std::net::TcpListener::bind`. The listener wrappers' own `bind_tcp` / `bind_std` do not match.
const DIRECT_BIND = /\bTcpListener\s*::\s*bind\s*\(/

/** Whether `path` (relative to `src-tauri/src`) may bind a listener itself. */
export function mayBindDirectly(path: string): boolean {
  const name = path.split('/').pop() ?? path
  return (
    path === 'host_listeners.rs' ||
    path.startsWith('bin/') ||
    name.endsWith('_tests.rs') ||
    name.includes('test_support') ||
    name.includes('test_server') ||
    name.startsWith('fake')
  )
}

/** The 1-based lines of `source` that bind a listener directly; comments are skipped. */
export function directBinds(source: string): number[] {
  const lines: number[] = []
  source.split('\n').forEach((text, index) => {
    const code = text.replace(/\/\/.*$/, '')
    if (DIRECT_BIND.test(code)) lines.push(index + 1)
  })
  return lines
}
