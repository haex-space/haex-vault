/** The icon for a file by its media type: images, audio, video and text differ, the rest is a file. */
export function mimeIcon(mime: string | null): string {
  const type = mime ?? ''
  if (type.startsWith('image/')) return 'lucide:image'
  if (type.startsWith('video/')) return 'lucide:film'
  if (type.startsWith('audio/')) return 'lucide:music'
  if (type.startsWith('text/') || type === 'application/pdf')
    return 'lucide:file-text'
  return 'lucide:file'
}
