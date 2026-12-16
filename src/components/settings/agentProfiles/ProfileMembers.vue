<script setup lang="ts">
/**
 * The subjects in one agent profile (spec 083 US3, FR-016, revised 2026-12-12): external agents and
 * providers, each in exactly one profile, and below a provider its models, which follow it and are
 * read only. Each row names its kind ("Externer Agent", "Anbieter", "Lokaler Agent") and the device
 * it is registered on. A field puts another external agent or provider into this profile and says
 * which profile it leaves; its bin sends it back to "Standard", which holds everyone in no other
 * profile and has no bin. Both run the guardrail action `settings.agents.profiles.assign`, which no
 * agent can call.
 */
import { toast } from 'vue-sonner'
import { groupByProvider, kindLabelKey, modelName } from '~/lib/agents/profiles'
import type { AgentSubjectView } from '~/types/bindings/AgentSubjectView'

const props = defineProps<{
  profileId: string
  members: AgentSubjectView[]
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const store = useAgentProfilesStore()

/** The profile "Standard" has the id the store's first entry carries. */
const standardId = computed(
  () => store.profiles.find((profile) => profile.isStandard)?.id ?? '',
)
const isStandard = computed(
  () => !!standardId.value && props.profileId === standardId.value,
)
const grouped = computed(() => groupByProvider(props.members))
const adding = ref('')
const busy = ref(false)

function where(subject: AgentSubjectView): string {
  const parts = [t(kindLabelKey(subject.kind))]
  if (subject.device) parts.push(subject.device)
  if (subject.missing) parts.push(t('agentProfiles.model.missing'))
  if (subject.kind === 'builtin') {
    parts.push(t('agentProfiles.provider.viaProvider'))
  }
  return parts.join(' · ')
}

/** The profile a subject is in now, when it is not "Standard": putting it here leaves that one. */
function formerProfile(subject: AgentSubjectView): string | null {
  return subject.profiles[0]?.name ?? null
}

function candidateLabel(subject: AgentSubjectView): string {
  const name =
    subject.kind === 'provider'
      ? t('agentProfiles.provider.candidate', { name: subject.name })
      : subject.name
  const former = formerProfile(subject)
  return former
    ? t('agentProfiles.members.moveFrom', { name, from: former })
    : name
}

/** What the field puts here: every external agent and provider that is in another profile. */
const candidates = computed(() => [
  { value: '', label: t('agentProfiles.members.add') },
  ...store.subjects
    .filter(
      (subject) =>
        subject.kind !== 'builtin' && subject.profileId !== props.profileId,
    )
    .map((subject) => ({
      value: subject.subject,
      label: candidateLabel(subject),
    })),
])
/** Only an agent or provider that has a row in this profile has a bin; "Standard" has none. */
const removable = (member: AgentSubjectView) =>
  !isStandard.value &&
  member.kind !== 'builtin' &&
  member.profiles.some((profile) => profile.id === props.profileId)

async function setAsync(subject: string, member: boolean) {
  if (busy.value) return
  busy.value = true
  try {
    await store.setMemberAsync(subject, props.profileId, member)
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
    adding.value = ''
  }
}

function onAdd(subject: string) {
  if (!subject) return
  void setAsync(subject, true)
}
</script>

<template>
  <SettingsGroup
    :label="t('agentProfiles.members.title')"
    data-testid="agent-profile-members"
  >
    <template v-for="member in grouped.rest" :key="member.subject">
      <SettingsRow
        icon="lucide:bot"
        :title="member.name"
        :description="where(member)"
        data-testid="agent-profile-member"
        :data-subject="member.subject"
      >
        <UiButtonDelete
          v-if="removable(member)"
          :label="t('agentProfiles.members.removeNamed', { name: member.name })"
          :disabled="busy"
          data-testid="agent-profile-member-remove"
          @click="setAsync(member.subject, false)"
        />
      </SettingsRow>
    </template>
    <AgentsProviderGroup
      v-for="group in grouped.groups"
      :key="group.key"
      :label="group.provider ?? t('agentProfiles.models.local')"
      :count="group.items.length"
    >
      <SettingsRow
        v-if="group.providerSubject"
        icon="lucide:layers"
        :title="t('agentProfiles.provider.memberOfProvider')"
        :description="t('agentProfiles.kind.provider')"
        data-testid="agent-profile-member"
        :data-subject="group.providerSubject.subject"
      >
        <UiButtonDelete
          v-if="removable(group.providerSubject)"
          :label="
            t('agentProfiles.members.removeNamed', {
              name: group.providerSubject.name,
            })
          "
          :disabled="busy"
          data-testid="agent-profile-member-remove"
          @click="setAsync(group.providerSubject.subject, false)"
        />
      </SettingsRow>
      <template v-for="member in group.items" :key="member.subject">
        <SettingsRow
          icon="lucide:bot"
          :title="modelName(member)"
          :description="where(member)"
          data-testid="agent-profile-member"
          :data-subject="member.subject"
        >
          <UiButtonDelete
            v-if="removable(member)"
            :label="
              t('agentProfiles.members.removeNamed', { name: member.name })
            "
            :disabled="busy"
            data-testid="agent-profile-member-remove"
            @click="setAsync(member.subject, false)"
          />
        </SettingsRow>
      </template>
    </AgentsProviderGroup>
    <SettingsRow
      v-if="members.length === 0"
      :title="t('agentProfiles.members.none')"
    />
    <SettingsRow
      v-if="standardId && (!isStandard || candidates.length > 1)"
      :title="t('agentProfiles.members.addLabel')"
      label-for="agent-profile-add"
    >
      <SettingsSelect
        id="agent-profile-add"
        :model-value="adding"
        class="w-72 max-w-full"
        :options="candidates"
        :disabled="busy"
        data-testid="agent-profile-add"
        @update:model-value="onAdd"
      />
    </SettingsRow>
  </SettingsGroup>
</template>
