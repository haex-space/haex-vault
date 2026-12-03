<script setup lang="ts">
/**
 * The progress of a vault that goes over to a new device (spec 106, user story 1), the same on the
 * main device and on the new device: the squirrel gnawing its acorn for as long as this is shown, the
 * bar, and one line with the percent, how much has gone over of how much there is, and the speed.
 * Each part is left out while it is not known: no size before the host said how much there is, no
 * speed before one could be measured or once the data stopped. The speed is the file sync's
 * (`SyncRuleSpeed`), so a speed reads the same in both places. At the end of the line sits the
 * connection info of the other device (how the two are connected), the same one every place that
 * shows another device uses.
 *
 * A link that broke off is `paused` (spec 106, user story 3): the squirrel and the speed are gone,
 * the bar stays where it stopped, and a standing state says what the link waits for. Continuing is
 * automatic, so the only thing the person can do is give up (`cancel`).
 */
import type { LinkProgress } from '@bindings/LinkProgress'
import { linkPercent, pausedText, sizeText } from '~/lib/sync/linkProgress'

const props = defineProps<{
  /** How far the vault has gone over; `null` until the host knows how much there is. */
  progress: LinkProgress | null
  /** What is happening, already translated by the view that shows this. */
  label: string
  /** The other device's endpoint id, for the connection info; `null` while it is not known. */
  remoteId?: string | null
  /** The link broke off and waits to be continued. */
  paused?: boolean
  /** While paused: a try to continue runs now. */
  reconnecting?: boolean
  /** While paused: the other device's name, when it is known. */
  name?: string | null
}>()

defineEmits<{
  /** The person gives up a paused link. */
  cancel: []
}>()

/** Host updates arrive once per MB; keep two samples for transfers around 100 kB/s. */
const SPEED_WINDOW_MS = 20_000

const { t } = useI18n()

const percent = computed(() => linkPercent(props.progress))
const size = computed(() => sizeText(props.progress))
const paused = computed(() =>
  pausedText(props.progress, props.name, props.reconnecting ?? false),
)
</script>

<template>
  <div class="flex w-full flex-col items-center gap-3">
    <FilesSquirrelNut
      v-if="!props.paused"
      class="size-20"
      data-testid="link-transfer-squirrel"
    />
    <p class="font-medium">{{ label }}</p>
    <UiProgress
      class="w-full max-w-md"
      :value="percent"
      :label="label"
      data-testid="link-transfer-bar"
    />
    <p class="text-sm text-muted-foreground">
      <span v-if="percent !== null" data-testid="link-progress-percent">{{
        t('link.percent', { percent })
      }}</span>
      <span v-if="size" data-testid="link-transfer-size">{{
        `${percent === null ? '' : ' · '}${t('link.size', { ...size })}`
      }}</span>
      <FilesSyncRuleSpeed
        v-if="!props.paused"
        :bytes="progress?.done ?? null"
        :window-ms="SPEED_WINDOW_MS"
        data-testid="link-transfer-speed"
      />
      <ConnectionInfo :remote-id="remoteId ?? null" />
    </p>
    <template v-if="props.paused">
      <p class="font-medium" role="status" data-testid="link-paused">
        {{
          paused.name === null
            ? paused.percent === null
              ? t('link.paused.titleUnnamedUnknown')
              : t('link.paused.titleUnnamed', { percent: paused.percent })
            : paused.percent === null
              ? t('link.paused.titleUnknown', { name: paused.name })
              : t('link.paused.title', {
                  name: paused.name,
                  percent: paused.percent,
                })
        }}
      </p>
      <p class="text-sm text-muted-foreground" data-testid="link-paused-hint">
        {{ t(`link.paused.${paused.hint}`) }}
      </p>
      <UiButton
        variant="outline"
        data-testid="link-paused-cancel"
        @click="$emit('cancel')"
      >
        {{ t('link.paused.cancel') }}
      </UiButton>
    </template>
  </div>
</template>
