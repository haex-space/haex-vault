import type { PendingPrompt } from './prompts.ts'

/** The prompts of the open conversation, and those parked with the others. */
export type PromptQueues = readonly [
  open: { value: PendingPrompt[] },
  parked: Map<string, PendingPrompt[]>,
]

/** Takes a prompt that was answered elsewhere off its queue; true when it was the last one. */
export function dropPrompt(
  requestId: string,
  ...[open, parked]: PromptQueues
): boolean {
  const others = (prompt: PendingPrompt) => prompt.requestId !== requestId
  const left = open.value.filter(others)
  let dropped = left.length < open.value.length
  if (dropped) open.value = left
  for (const [threadId, queued] of parked) {
    const stays = queued.filter(others)
    if (stays.length === queued.length) continue
    dropped = true
    if (stays.length) parked.set(threadId, stays)
    else parked.delete(threadId)
  }
  return dropped && !open.value.length && !parked.size
}
