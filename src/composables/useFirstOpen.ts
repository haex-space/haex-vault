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
  /** Existing or generated name parts shown as editable first-open defaults. */
  const contactNameParts = ref({ givenName: '', familyName: '' })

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
    contactNameParts.value = {
      givenName: own.head.givenName ?? '',
      familyName: own.head.familyName ?? '',
    }
    steps.value = firstOpenSteps({
      deviceNamed,
      contactCardAsked: asked !== null,
      // Generated values are defaults, not a user answer: an unasked contact step must still show.
      ownContactNamed: asked !== null,
      deviceCount: devices.length,
    })
  }

  /** Remembers that the contact card was asked, so no device asks it again. */
  const markContactAskedAsync = () =>
    prefs.setPrefAsync({ kind: 'vault' }, CONTACT_CARD_PREF, 'asked')

  /**
   * Writes the name on the own contact card, as name parts: the display name of "Ich" stays
   * unset (spec 060 FR-003). A card without a name writes nothing.
   */
  async function saveContactNameAsync(
    givenName: string,
    familyName: string,
  ): Promise<void> {
    const [given, family] = [givenName.trim(), familyName.trim()]
    if (given || family) {
      await contacts.updateAsync(SELF_CONTACT_ID, {
        ...(given ? { givenName: given } : {}),
        ...(family ? { familyName: family } : {}),
      })
    }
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
    contactNameParts,
    loadAsync,
    saveContactNameAsync,
    saveDeviceNameAsync,
  }
}
