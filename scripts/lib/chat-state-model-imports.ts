/** Loads the model lifecycle modules that the chat-state sandbox now executes as real code. */
export function resolveChatStateModelImport(
  specifier: string,
  req: (specifier: string) => unknown,
  run: (path: string, req: (specifier: string) => unknown) => unknown,
  composablePath: (name: string) => string,
  repoRoot: string,
  resolvePath: (...parts: string[]) => string,
): unknown | undefined {
  if (specifier === './useModelLoadEvents')
    return run(composablePath('useModelLoadEvents'), req)
  if (specifier === '~/lib/models/servers')
    return run(resolvePath(repoRoot, 'src/lib/models/servers.ts'), req)
  if (specifier === '~/lib/models/loadPhase')
    return run(resolvePath(repoRoot, 'src/lib/models/loadPhase.ts'), req)
  if (specifier === '~/lib/models/delegateQuestions')
    return run(
      resolvePath(repoRoot, 'src/lib/models/delegateQuestions.ts'),
      req,
    )
  return undefined
}
