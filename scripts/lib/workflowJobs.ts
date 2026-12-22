// The jobs of a GitHub workflow file by name, each as the text of its block. Enough for checks
// that ask which steps, secrets or permissions a job holds, without a YAML parser.
export function workflowJobs(workflow: string): Map<string, string> {
  const start = workflow.search(/^jobs:\n/m)
  const body = start < 0 ? '' : workflow.slice(start)
  const heads = [...body.matchAll(/^ {2}([\w-]+):\n/gm)]
  return new Map(
    heads.map((head, i) => [
      head[1]!,
      body.slice(head.index, heads[i + 1]?.index),
    ]),
  )
}
