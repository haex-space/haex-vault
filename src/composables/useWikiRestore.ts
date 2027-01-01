import { toast } from 'vue-sonner'

/** Takes pages out of the trash. `restoring` holds the page that is being restored. */
export function useWikiRestore() {
  const { errString } = useErrorString()
  const store = useWikiStore()
  const restoring = ref<string | null>(null)

  async function restoreAsync(id: string) {
    if (restoring.value) return
    restoring.value = id
    try {
      await store.setTrashedAsync(id, false)
    } catch (error) {
      toast.error(errString(error))
    } finally {
      restoring.value = null
    }
  }

  return { restoring, restoreAsync }
}
