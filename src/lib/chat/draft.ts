// What the message field holds when text arrives from elsewhere than the keyboard, or after a send.

/** A dictated transcript follows what already stands in the field (spec 008 FR-004), separated by
 * one space unless the draft ends in a space or a new line. */
export function appendTranscript(draft: string, transcript: string): string {
  if (!draft.trim()) return transcript
  const separator = /\s$/.test(draft) ? '' : ' '
  return draft + separator + transcript.trimStart()
}

/** The draft after `sent` went out: what was added as a new message while the send ran stays.
 * A draft that was changed in any other way stays whole. */
export function draftAfterSend(draft: string, sent: string): string {
  if (!draft.startsWith(sent)) return draft
  const added = draft.slice(sent.length)
  return !added || /^\s/.test(added) ? added.trimStart() : draft
}
