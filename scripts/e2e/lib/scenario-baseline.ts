import { readFileSync } from 'node:fs'

export function scenarioEnvWithNeutralBaseline(
  env: NodeJS.ProcessEnv,
  scenarioEnv: NodeJS.ProcessEnv,
): NodeJS.ProcessEnv {
  const childEnv = { ...env, ...scenarioEnv }
  const baselineFile = childEnv.NEUTRAL_BASELINE_FILE
  if (baselineFile)
    childEnv.NEUTRAL_BASELINE = readFileSync(baselineFile, 'utf8')
  return childEnv
}
