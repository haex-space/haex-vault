import { SELF_CONTACT_ID } from '~/lib/contacts/self'
import {
  CONTACT_CARD_PREF,
  firstOpenSteps,
  type FirstOpenStep,
} from '~/lib/onboarding/firstOpen'

/**
 * The first-open questions of the workspace (spec 104): a name for this device, and on the very
 * first open of a vault the name on the own contact card. Reads what is known, offers the steps
 * still open and writes the answers.
 */
export function useFirstOpen() {
  const device = useDevice()
  const contacts = useContacts()
  const prefs = usePreferences()

  const steps = ref<FirstOpenStep[]>([])
  /** The name this device suggests for itself: its host name, if the system gives one. */
  const hostname = ref<string | null>(null)

  /** Reads the facts and sets the steps still to ask; empty once nothing is left. */
  async function loadAsync(): Promise<void> {
    const info = await device.currentDeviceInfoAsync()
    hostname.value = info.hostname
    const deviceNamed = info.alias !== null
    if (deviceNamed) {
      steps.value = firstOpenSteps({
        deviceNamed,
        contactCardAsked: true,
        ownContactNamed: true,
        deviceCount: 0,
      })
      return
    }
    const [devices, asked, own] = await Promise.all([
      device.listVaultDevicesAsync(),
      prefs.getPrefAsync({ kind: 'vault' }, CONTACT_CARD_PREF),
      contacts.getAsync(SELF_CONTACT_ID),
    ])
    steps.value = firstOpenSteps({
      deviceNamed,
      contactCardAsked: asked !== null,
      ownContactNamed: own.name.trim().length > 0,
      deviceCount: devices.length,
    })
  }

  /** Remembers that the contact card was asked, so no device asks it again. */
  const markContactAskedAsync = () =>
    prefs.setPrefAsync({ kind: 'vault' }, CONTACT_CARD_PREF, 'asked')

  /** Writes the name on the own contact card; an empty name writes nothing. */
  async function saveContactNameAsync(name: string): Promise<void> {
    const trimmed = name.trim()
    if (trimmed)
      await contacts.updateAsync(SELF_CONTACT_ID, { displayName: trimmed })
    await markContactAskedAsync()
    steps.value = steps.value.filter((step) => step !== 'contact')
  }

  /** Names this device. */
  async function saveDeviceNameAsync(alias: string): Promise<void> {
    await device.updateDeviceAliasAsync(alias.trim())
    steps.value = steps.value.filter((step) => step !== 'device')
  }

  return {
    steps,
    hostname,
    loadAsync,
    saveContactNameAsync,
    saveDeviceNameAsync,
  }
}
