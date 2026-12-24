# Contract: the report file, version 1

One JSON document per run, and a text rendering of the same content for people. The merge script reads version 1 only and
names a file that is not one.

```text
Report {
  schema: 1,
  runId: string,
  vaultKind: "published" | "custom",
  startedAt: string,            // RFC 3339, UTC
  endedAt: string,
  state: "done" | "stopped" | "interrupted",
  summary: { passed, failed, skipped, notApplicable, measurements: number },
  environment: {
    os: string, osVersion: string, arch: string,
    webView: string, webViewVersion: string,
    appVersion: string, deviceModel: string | null,
    memoryBytes: number, freeBytes: number,
    referenceDevice: boolean,
  },
  results: [{
    suite: string, checkId: string, name: string,
    outcome: "passed" | "failed" | "skipped" | "notApplicable" | "measurement",
    durationMs: number,
    detail: string | null,
    tried: string | null,        // failures: what was tried
    value: number | null, unit: string | null, target: number | null, judged: boolean | null,
    source: string,              // "app" or the extension id that delivered it
    sourceName: string | null,
  }],
  droppedRows: [{ source: string, count: number, reason: string }],
  logLines: string[],            // the lines of the diagnostic log from the run
}
```

## Rules

- No field holds an entry, a password, a key or other content of the vault (FR-013). There is no free-form map.
- `logLines` are the lines the sink wrote; the sink writes no vault content (spec 098 FR-009).
- The scrubbed copy replaces the home folder, user name, host name and network addresses (R12); the private report does not.
- A report is not authenticated: it is a claim of its sender, and the maintainers treat it as one (spec, assumptions).
- The text rendering lists the environment, then the failed checks with `tried` and `detail`, then the rest, then the dropped rows.
