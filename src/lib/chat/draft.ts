// What the message field holds when text arrives from elsewhere than the keyboard, or after a failed send.

/** A dictated transcript follows what already stands in the field (spec 008 FR-004), separated by
 * one space unless the draft ends in a space or a new line. */
export function appendTranscript(draft: string, transcript: string): string {
  if (!draft.trim()) return transcript
  const separator = /\s$/.test(draft) ? '' : ' '
  return draft + separator + transcript.trimStart()
}

/** The field after `sent` did not go out. The field is emptied when a send starts, so whatever
 * stands in it now is new input and stays, behind the text to send again. */
export function restoreAfterFailedSend(draft: string, sent: string): string {
  return draft ? appendTranscript(sent, draft) : sent
}
