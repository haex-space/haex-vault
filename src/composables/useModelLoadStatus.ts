import { computed, type Ref } from 'vue'
import {
  canSkipChecks as phaseCanSkipChecks,
  loadingLabelKey,
} from '~/lib/models/loadPhase'

export function useModelLoadStatus(
  phase: Readonly<Ref<string | null>>,
  modelName: Readonly<Ref<string>>,
  providerName: Readonly<Ref<string | null>>,
  translate: (key: string, params: Record<string, string>) => string,
  skip: () => Promise<void>,
  onError: (error: unknown) => void,
) {
  const loadingLabel = computed<string | null>(() => {
    const key = loadingLabelKey(phase.value)
    return key
      ? translate(key, {
          modelName: modelName.value,
          providerName: providerName.value ?? '',
        })
      : null
  })
  const canSkipChecks = computed(() => phaseCanSkipChecks(phase.value))
  async function skipChecks() {
    try {
      await skip()
    } catch (error) {
      onError(error)
    }
  }
  return { loadingLabel, canSkipChecks, skipChecks }
}
