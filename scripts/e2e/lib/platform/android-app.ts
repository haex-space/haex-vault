// What names the app on an Android device: its package, its activity and the permissions the scenarios
// set (spec 043, contract e2e-android.md).
export const PACKAGE = 'space.haex.vault'
export const ACTIVITY = `${PACKAGE}/.MainActivity`

export const NOTIFICATIONS = 'android.permission.POST_NOTIFICATIONS'
export const MICROPHONE = 'android.permission.RECORD_AUDIO'
export const ALL_FILES = 'MANAGE_EXTERNAL_STORAGE' // the app op of "Zugriff auf alle Dateien" (API 30 on)
