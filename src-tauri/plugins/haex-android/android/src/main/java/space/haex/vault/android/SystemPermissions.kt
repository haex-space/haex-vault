package space.haex.vault.android

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject

/**
 * What the system says about its permissions beyond the plugin's own `checkPermissions`, and the
 * pages of its settings where the person changes them (spec 044 FR-039, spec 106, spec 127).
 */
class SystemPermissions(private val activity: Activity) {
    /**
     * Whether haex-vault may read and write the shared storage (`granted`): "Zugriff auf alle
     * Dateien" from API 30 on, the storage permissions before. `page` says whether the system has a
     * page for it, which is so from API 30 on.
     */
    fun allFilesAccess(): JSObject {
        val page = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
        val granted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            listOf(
                Manifest.permission.READ_EXTERNAL_STORAGE,
                Manifest.permission.WRITE_EXTERNAL_STORAGE,
            ).all { activity.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }
        }
        val result = JSObject()
        result.put("granted", granted)
        result.put("page", page)
        return result
    }

    /**
     * Opens the system's page for "Zugriff auf alle Dateien" (API 30 on): haex-vault's own page, else
     * the list of all apps where a system has no page per app. The person comes back by themselves;
     * the window checks again then (research R11). Before API 30 nothing opens (`opened` false) and
     * the core asks for the storage permission instead.
     */
    fun openAllFilesPage(invoke: Invoke) {
        val result = JSObject()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            result.put("opened", false)
            invoke.resolve(result)
            return
        }
        activity.runOnUiThread {
            try {
                activity.startActivity(
                    Intent(
                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.parse("package:${activity.packageName}"),
                    )
                )
            } catch (e: ActivityNotFoundException) {
                activity.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
            }
            result.put("opened", true)
            invoke.resolve(result)
        }
    }

    /**
     * Whether this system has the permission `name`. The system answers, not a version number: one
     * that does not know a permission does not ask for it either.
     */
    fun known(name: String): Boolean =
        try {
            activity.packageManager.getPermissionInfo(name, 0)
            true
        } catch (e: PackageManager.NameNotFoundException) {
            false
        }

    /** Opens haex-vault's page in the system's settings, where a refused permission can be allowed. */
    fun openAppPage(invoke: Invoke) {
        activity.runOnUiThread {
            try {
                activity.startActivity(
                    Intent(
                        Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        Uri.parse("package:${activity.packageName}"),
                    )
                )
                invoke.resolve()
            } catch (e: ActivityNotFoundException) {
                invoke.reject("the system has no settings page for apps")
            }
        }
    }
}
