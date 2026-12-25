import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap, type FlowInstance } from '../lib/flows.ts'
import { assignProvider, createProfile } from '../lib/agent-profiles.ts'

type Subject = { subject: string; profileId: string }
type Detail = { members: Array<{ subject: string }> }

// A provider that is a member and has no record stands in, as in `agent-profiles.test.ts` (M5): the
// membership does not need the record, and the rig's vault has no provider.
const PROVIDER = '00000000-0000-4000-8000-0000000e2e02'
const SUBJECT = `provider:${PROVIDER}`

async function profileOf(instance: FlowInstance): Promise<string | undefined> {
  const subjects = unwrap<Subject[]>(
    'agent_subjects_list',
    await instance.invoke('agent_subjects_list'),
  )
  return subjects.find((subject) => subject.subject === SUBJECT)?.profileId
}

async function membersOf(
  instance: FlowInstance,
  profileId: string,
): Promise<string[]> {
  const detail = unwrap<Detail>(
    'agent_profile_get',
    await instance.invoke('agent_profile_get', { args: { id: profileId } }),
  )
  return detail.members.map((member) => member.subject)
}

// Spec 083 FR-035, quickstart M-Abo: a provider is in one profile, and when two devices of one vault
// put it into different profiles the later write wins on both, with no second membership left. A
// profile made on one device shows on the other; the laptop puts the provider into the first, the
// phone into the second, the laptop into the first again, each time the other device follows. A
// device that was stopped while the other moved the provider catches up on it, and choosing the profile
// it is in already counts as a write.
scenario('agent-profiles-two-devices', { timeoutMs: 420_000 }, async (ctx) => {
  const g = await ctx.group({ users: { anna: ['laptop', 'phone'] } })
  const laptop = g.device('anna/laptop')
  const phone = g.device('anna/phone')

  const first = await createProfile(laptop.page, 'Erstes')
  const second = await createProfile(laptop.page, 'Zweites')
  await ctx.waitFor(
    'the profiles of the laptop to show on the phone',
    async () => {
      try {
        await membersOf(phone.page, first)
        await membersOf(phone.page, second)
        return true
      } catch {
        return false
      }
    },
    { timeoutMs: 40_000, fixed: true },
  )
  ctx.step('profiles made on one device show on the other')

  const follows = async (device: typeof laptop, profileId: string) => {
    await ctx.waitFor(
      `the provider to be in the profile ${profileId} on ${device.address}`,
      async () => (await profileOf(device.page)) === profileId,
      { timeoutMs: 40_000, fixed: true },
    )
  }
  const inOnlyOne = async (device: typeof laptop, profileId: string) => {
    const other = profileId === first ? second : first
    assert.ok(
      (await membersOf(device.page, profileId)).includes(SUBJECT),
      `${device.address}: the profile lists the provider`,
    )
    assert.ok(
      !(await membersOf(device.page, other)).includes(SUBJECT),
      `${device.address}: the other profile does not`,
    )
  }

  await assignProvider(laptop.page, PROVIDER, first)
  await follows(phone, first)
  ctx.step('the provider put into a profile on the laptop follows on the phone')

  await assignProvider(phone.page, PROVIDER, second)
  await follows(laptop, second)
  await follows(phone, second)
  await inOnlyOne(laptop, second)
  await inOnlyOne(phone, second)
  ctx.step('the later write of the phone wins on both, in one profile only')

  await assignProvider(laptop.page, PROVIDER, first)
  await follows(phone, first)
  await follows(laptop, first)
  await inOnlyOne(laptop, first)
  await inOnlyOne(phone, first)
  ctx.step('the later write of the laptop wins again')

  await phone.stop()
  await assignProvider(laptop.page, PROVIDER, second)
  await phone.start()
  await follows(phone, second)
  await inOnlyOne(phone, second)
  ctx.step('a device that was stopped catches up on the later write')

  // Choosing the profile the provider is in already is a write too: the laptop is stopped while the
  // phone moves the provider to the first profile, the phone stops, and the laptop, which still
  // sees the second, picks the second again. That choice is the later one, so it wins when the
  // phone's older write reaches it; a choice that is not recorded because the value did not change
  // would lose against that write.
  await laptop.stop()
  await assignProvider(phone.page, PROVIDER, first)
  await phone.stop()
  await laptop.start()
  assert.equal(
    await profileOf(laptop.page),
    second,
    'the laptop did not see the move of the phone while it was stopped',
  )
  await assignProvider(laptop.page, PROVIDER, second)
  await phone.start()
  await follows(phone, second)
  await follows(laptop, second)
  await inOnlyOne(laptop, second)
  await inOnlyOne(phone, second)
  ctx.step('choosing the profile it is in already is a later write too')
})
