<script setup lang="ts">
useHead({ title: 'HaexVault' })

// Spec 060 FR-018a: a link of a share is parked until a vault is open.
const route = useRoute()
const deepLink = useDeepLink()
onMounted(() => {
  void deepLink.init()
})
</script>

<template>
  <div>
    <NuxtPage />
    <!-- Spec 111 T018: a test vault is named in every window of an open vault. -->
    <SettingsDeveloperTestVaultBanner v-if="route.params.instance" />
    <ShadcnSonnerToaster position="bottom-right" />
    <ScanOverlay />
    <PermissionsLocalNetworkSheet />
  </div>
</template>
