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

/**
 * `source` with comments and string contents blanked out, line breaks kept, so offsets and line
 * numbers stay those of the file. Handles nested block comments, `//` comments, strings with
 * escapes, raw strings (`r#"..."#`) and character literals (`'"'`).
 */
export function withoutCommentsAndStrings(source: string): string {
  let out = ''
  let i = 0
  const keep = (text: string) => text.replace(/[^\n]/g, ' ')
  while (i < source.length) {
    const rest = source.slice(i)
    if (rest.startsWith('//')) {
      const end = source.indexOf('\n', i)
      const stop = end === -1 ? source.length : end
      out += keep(source.slice(i, stop))
      i = stop
    } else if (rest.startsWith('/*')) {
      let depth = 1
      let j = i + 2
      while (j < source.length && depth > 0) {
        if (source.startsWith('/*', j)) {
          depth += 1
          j += 2
        } else if (source.startsWith('*/', j)) {
          depth -= 1
          j += 2
        } else {
          j += 1
        }
      }
      out += keep(source.slice(i, j))
      i = j
    } else if (/^b?r#*"/.test(rest)) {
      const hashes = /^b?r(#*)"/.exec(rest)![1]
      const close = `"${hashes}`
      const end = source.indexOf(close, i + rest.indexOf('"') + 1)
      const stop = end === -1 ? source.length : end + close.length
      out += keep(source.slice(i, stop))
      i = stop
    } else if (rest.startsWith('"') || rest.startsWith('b"')) {
      let j = i + (rest.startsWith('b') ? 2 : 1)
      while (j < source.length && source[j] !== '"')
        j += source[j] === '\\' ? 2 : 1
      out += keep(source.slice(i, j + 1))
      i = j + 1
    } else if (/^'(\\.[^']*|[^\\'])'/.test(rest)) {
      const length = /^'(\\.[^']*|[^\\'])'/.exec(rest)![0].length
      out += keep(source.slice(i, i + length))
      i += length
    } else {
      out += source[i]
      i += 1
    }
  }
  return out
}

/** The 1-based lines of `source` that bind a listener directly; comments and strings are skipped. */
export function directBinds(source: string): number[] {
  const code = withoutCommentsAndStrings(source)
  const lines: number[] = []
  for (const match of code.matchAll(new RegExp(DIRECT_BIND, 'g'))) {
    lines.push(code.slice(0, match.index).split('\n').length)
  }
  return lines
}
