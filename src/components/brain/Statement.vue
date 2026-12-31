<script setup lang="ts">
/**
 * What a claim of the knowledge base says, with everything that limits it: negation, hedges, scope,
 * additions and who holds the position.
 */
import type { ShownStatement } from '~/lib/brain/statement'

defineProps<{ statement: ShownStatement }>()

const { t } = useI18n()
</script>

<template>
  <div>
    <p class="font-medium break-words">
      <span v-if="statement.negated" class="text-destructive">
        {{ t('chat.permission.knowledge.negated') }}
      </span>
      <span class="whitespace-pre-wrap">{{ statement.text }}</span>
      <template v-if="statement.order">
        {{ t(`chat.permission.knowledge.order.${statement.order.relation}`) }}
        {{ statement.order.other }}
      </template>
    </p>
    <p v-if="statement.hedges.length">
      {{ t('chat.permission.knowledge.hedged') }}
      {{
        statement.hedges
          .map((hedge) => t(`chat.permission.knowledge.hedge.${hedge}`))
          .join(', ')
      }}
    </p>
    <p v-if="statement.scope" class="break-words">
      {{ t('chat.permission.knowledge.scope') }}
      {{ statement.scope }}
    </p>
    <p v-if="statement.qualifiers" class="break-words">
      {{ t('chat.permission.knowledge.qualifiers') }}
      {{ statement.qualifiers }}
    </p>
    <p v-if="statement.holder" class="break-words">
      {{ t('chat.permission.knowledge.holder') }}
      {{ statement.holder.name }}
      {{ statement.holder.on }}
    </p>
  </div>
</template>
