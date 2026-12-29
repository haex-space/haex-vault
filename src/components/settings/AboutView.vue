<script setup lang="ts">
import { getVersion } from '@tauri-apps/api/app'
import { invoke } from '@tauri-apps/api/core'
import type { DeviceAboutInfo } from '@bindings/DeviceAboutInfo'
import { useSettingsDevice } from '~/components/settings/deviceContext'
import { formatFileSize } from '~/lib/passwords/format'

const { t } = useI18n()
const device = useSettingsDevice()
const info = ref<DeviceAboutInfo | null>(null)
const appVersion = ref<string | null>(null)

const versionDescription = computed(
  () => appVersion.value ?? t('settings.appVersion.unavailable'),
)

const hardwareRows = computed(() => {
  if (!info.value) return []

  const rows: Array<{ id: string; title: string; value: string }> = []
  if (info.value.deviceModel) {
    rows.push({
      id: 'model',
      title: t('settings.about.hardwareModel'),
      value: info.value.deviceModel,
    })
  }
  if (info.value.memoryBytes !== null) {
    rows.push({
      id: 'memory',
      title: t('settings.about.memory'),
      value: formatFileSize(info.value.memoryBytes),
    })
  }
  if (info.value.processor) {
    rows.push({
      id: 'processor',
      title: t('settings.about.processor'),
      value: info.value.processor,
    })
  }
  for (const [index, adapter] of info.value.graphicsAdapters.entries()) {
    if (adapter.trim()) {
      rows.push({
        id: `graphics-${index}`,
        title: t('settings.about.graphics'),
        value: adapter,
      })
    }
  }
  for (const [index, disk] of info.value.disks.entries()) {
    rows.push({
      id: `disk-${index}`,
      title: disk.name
        ? `${t('settings.about.diskCapacity')} (${disk.name})`
        : t('settings.about.diskCapacity'),
      value: formatFileSize(disk.totalBytes),
    })
  }
  return rows
})

const operatingSystemRows = computed(() => {
  if (!info.value) return []
  const values = [
    [t('settings.about.operatingSystem'), info.value.operatingSystem],
    [t('settings.about.architecture'), info.value.architecture],
    [t('settings.about.kernelVersion'), info.value.kernelVersion],
    [t('settings.about.desktopEnvironment'), info.value.desktopEnvironment],
    [t('settings.about.windowSystem'), info.value.windowSystem],
  ] as const

  return values.flatMap(([title, value], index) =>
    value?.trim() ? [{ id: `system-${index}`, title, value }] : [],
  )
})

onMounted(() => {
  void invoke<DeviceAboutInfo>('device_about_info')
    .then((value) => {
      info.value = value
    })
    .catch(() => {
      info.value = null
    })

  void getVersion()
    .then((value) => {
      appVersion.value = value.trim() || null
    })
    .catch(() => {
      appVersion.value = null
    })
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <SettingsAliasSetting
      :current-alias="device.info.value.alias ?? ''"
      :description="t('settings.about.deviceNameDescription')"
      @saved="device.reloadAsync"
    />

    <SettingsGroup :label="t('settings.about.groups.application')">
      <SettingsRow
        :title="t('settings.appVersion.title')"
        :fields="true"
        data-testid="settings-app-version"
      >
        {{ versionDescription }}
      </SettingsRow>
    </SettingsGroup>

    <SettingsGroup
      v-if="hardwareRows.length"
      :label="t('settings.about.groups.hardware')"
    >
      <SettingsRow
        v-for="row in hardwareRows"
        :key="row.id"
        :title="row.title"
        :fields="true"
      >
        {{ row.value }}
      </SettingsRow>
    </SettingsGroup>

    <SettingsGroup
      v-if="operatingSystemRows.length"
      :label="t('settings.about.groups.operatingSystem')"
    >
      <SettingsRow
        v-for="row in operatingSystemRows"
        :key="row.id"
        :title="row.title"
        :fields="true"
      >
        {{ row.value }}
      </SettingsRow>
    </SettingsGroup>
  </div>
</template>
