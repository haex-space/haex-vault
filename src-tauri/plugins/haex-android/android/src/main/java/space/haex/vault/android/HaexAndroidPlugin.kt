package space.haex.vault.android

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.OpenableColumns
import android.provider.Settings
import android.view.WindowManager
import android.webkit.WebView
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.concurrent.Executors

@InvokeArg
class UriArgs {
    lateinit var uri: String
}

@InvokeArg
class SecureArgs {
    var enabled: Boolean = true
}

@InvokeArg
class ScreenArgs {
    var on: Boolean = false
}

@InvokeArg
class InsetsArgs {
    lateinit var channel: Channel
}

@InvokeArg
class NetworkArgs {
    lateinit var channel: Channel
}

@InvokeArg
class SharedFilesArgs {
    lateinit var channel: Channel
}

/** `Manifest.permission.ACCESS_LOCAL_NETWORK` of API 37, by name: the plugin compiles against 36. */
private const val ACCESS_LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"

@InvokeArg
class ShareFileArgs {
    lateinit var path: String
    lateinit var mime: String
}

@InvokeArg
class ShortcutArgs {
    lateinit var id: String
    lateinit var label: String
}

/**
 * haex-vault's Android platform code (spec 043, ADR-0010); the core calls it directly. The core asks for
 * the microphone (FR-029), before API 30 the storage (spec 044 FR-039), the address book (spec
 * 051 FR-017), the local network (spec 106 FR-021) and the camera (spec 085) through the plugin's own
 * `checkPermissions`/`requestPermissions`.
 */
@TauriPlugin(
    permissions = [
        Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = "microphone"),
        Permission(
            strings = [
                Manifest.permission.READ_EXTERNAL_STORAGE,
                Manifest.permission.WRITE_EXTERNAL_STORAGE,
            ],
            alias = "storage",
        ),
        Permission(
            strings = [Manifest.permission.READ_CONTACTS, Manifest.permission.WRITE_CONTACTS],
            alias = "contacts",
        ),
        Permission(strings = [ACCESS_LOCAL_NETWORK], alias = "localNetwork"),
        Permission(strings = [Manifest.permission.CAMERA], alias = "camera"),
    ]
)
class HaexAndroidPlugin(private val activity: Activity) : Plugin(activity) {
    @Volatile private var insetsChannel: Channel? = null
    @Volatile private var lastInsets: JSObject? = null
    private val contacts by lazy { ContactsProvider(activity) }
    private val sharedFiles = SharedFilesIntake(activity)
    private val passShortcut = PassShortcut(activity)

    /** The address book's queries leave the calling thread (spec 051, contracts/android-plugin.md). */
    private val contactsThread = Executors.newSingleThreadExecutor()
    private val pinThread = Executors.newSingleThreadExecutor()

    /**
     * The window is drawn edge to edge, so the page must keep its controls clear of the system bars,
     * the display cutout and the keyboard itself (FR-011, FR-012). The space they take goes to the
     * core in CSS pixels; the default handling of the web view still runs.
     */
    override fun load(webView: WebView) {
        super.load(webView)
        // Spec 092 (FR-037): copies of an earlier process go first; then the share that started
        // this one, if it was one, is copied before its permission ends.
        sharedFiles.sweep()
        sharedFiles.handle(activity.intent)
        ViewCompat.setOnApplyWindowInsetsListener(webView) { view, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
            )
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            val density = view.resources.displayMetrics.density
            val next = JSObject()
            next.put("top", bars.top / density)
            next.put("right", bars.right / density)
            next.put("bottom", bars.bottom / density)
            next.put("left", bars.left / density)
            next.put("keyboard", maxOf(0, ime.bottom - bars.bottom) / density)
            lastInsets = next
            insetsChannel?.send(next)
            ViewCompat.onApplyWindowInsets(view, insets)
        }
        ViewCompat.requestApplyInsets(webView)
    }

    /** A share to the running app arrives here (the activity is `singleTask`). */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        sharedFiles.handle(intent)
    }

    /** Reports each file shared to haex-vault to the core's channel; earlier ones are reported now. */
    @Command
    fun watchSharedFiles(invoke: Invoke) {
        val args = invoke.parseArgs(SharedFilesArgs::class.java)
        sharedFiles.watch(args.channel)
        invoke.resolve()
    }

    /** Whether the launcher can pin a shortcut (spec 092, FR-038). */
    @Command
    fun pinShortcutSupported(invoke: Invoke) {
        val result = JSObject()
        result.put("supported", passShortcut.supported())
        invoke.resolve(result)
    }

    /**
     * Asks the launcher to pin a shortcut that opens a pass; the system asks the person to confirm.
     * Refused (`unsupported`) where the launcher cannot pin or the id or label is no good.
     */
    @Command
    fun pinPassShortcut(invoke: Invoke) {
        val args = invoke.parseArgs(ShortcutArgs::class.java)
        // `requestPinShortcut` is a call to the system server that can take seconds, so it runs off
        // the main thread; the answer goes back on it.
        pinThread.execute {
            val pinned = passShortcut.pin(args.id, args.label)
            activity.runOnUiThread {
                if (pinned) invoke.resolve() else invoke.reject("unsupported")
            }
        }
    }

    /**
     * Offers a copy of the diagnostic log (spec 098) to the system's share sheet. Only a file in
     * the cache's `diagnostic-log` folder is shared, and the file provider exposes nothing else;
     * any other path is refused (`unsupported`).
     */
    @Command
    fun shareFile(invoke: Invoke) {
        val args = invoke.parseArgs(ShareFileArgs::class.java)
        val folder = File(activity.cacheDir, DiagnosticLogFileProvider.FOLDER).canonicalFile
        val file = File(args.path).canonicalFile
        if (!file.isFile || file.parentFile != folder) {
            invoke.reject("unsupported")
            return
        }
        activity.runOnUiThread {
            try {
                val uri = FileProvider.getUriForFile(
                    activity,
                    "${activity.packageName}.${DiagnosticLogFileProvider.AUTHORITY_SUFFIX}",
                    file,
                )
                val send = Intent(Intent.ACTION_SEND).apply {
                    type = args.mime
                    putExtra(Intent.EXTRA_STREAM, uri)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                activity.startActivity(Intent.createChooser(send, null))
                invoke.resolve()
            } catch (error: Exception) {
                invoke.reject(error.message ?: "the share sheet did not open")
            }
        }
    }

    /** Sends the insets now and on every change to the core's channel. */
    @Command
    fun watchInsets(invoke: Invoke) {
        val args = invoke.parseArgs(InsetsArgs::class.java)
        insetsChannel = args.channel
        lastInsets?.let { args.channel.send(it) }
        invoke.resolve()
    }

    /**
     * Tells the core when the device moves to another network (FR-019, research R5): iroh cannot
     * see that from native code on Android. The network the device has when this is called is no
     * change; a later default network that differs from the last one is.
     */
    @Command
    fun watchNetwork(invoke: Invoke) {
        val args = invoke.parseArgs(NetworkArgs::class.java)
        val connectivity =
            activity.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val current = connectivity.activeNetwork
        connectivity.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            @Volatile private var last: Network? = current

            override fun onAvailable(network: Network) {
                if (network == last) return
                last = network
                args.channel.send(JSObject())
            }
        })
        invoke.resolve()
    }

    /**
     * The name the person gave the phone, else its model (research R10); the host name is
     * "localhost" on Android.
     */
    @Command
    fun deviceName(invoke: Invoke) {
        val result = JSObject()
        val named = Settings.Global.getString(activity.contentResolver, Settings.Global.DEVICE_NAME)
        result.put("name", if (named.isNullOrBlank()) Build.MODEL else named)
        invoke.resolve(result)
    }

    /** The model of the phone, for reports that must not hold the person's name for it. */
    @Command
    fun deviceModel(invoke: Invoke) {
        val result = JSObject()
        result.put("name", Build.MODEL)
        invoke.resolve(result)
    }

    /** The name a document provider shows for a chosen file (contract picked-file.md). */
    @Command
    fun displayName(invoke: Invoke) {
        val args = invoke.parseArgs(UriArgs::class.java)
        val result = JSObject()
        try {
            activity.contentResolver
                .query(Uri.parse(args.uri), arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor ->
                    if (cursor.moveToFirst() && !cursor.isNull(0)) {
                        result.put("name", cursor.getString(0))
                    }
                }
        } catch (e: Exception) {
            // No name then; the core falls back to the last part of the address.
        }
        invoke.resolve(result)
    }

    /**
     * Screen capture protection (FR-011a): no screenshots or recordings of the window, and an empty
     * preview in the recent apps view (API 33+), while a vault is open.
     */
    @Command
    fun setSecure(invoke: Invoke) {
        val args = invoke.parseArgs(SecureArgs::class.java)
        activity.runOnUiThread {
            if (args.enabled) {
                activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
            } else {
                activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                activity.setRecentsScreenshotEnabled(!args.enabled)
            }
            invoke.resolve()
        }
    }

    /**
     * Full window brightness while a code is shown large (spec 092, FR-008); off gives the control of
     * the brightness back to the system.
     */
    @Command
    fun setScreenBright(invoke: Invoke) {
        val args = invoke.parseArgs(ScreenArgs::class.java)
        activity.runOnUiThread {
            val attributes = activity.window.attributes
            attributes.screenBrightness = if (args.on) {
                WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_FULL
            } else {
                WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
            }
            activity.window.attributes = attributes
            invoke.resolve()
        }
    }

    /** Keeps the screen on while a code is shown large (spec 092, FR-008). */
    @Command
    fun setKeepScreenOn(invoke: Invoke) {
        val args = invoke.parseArgs(ScreenArgs::class.java)
        activity.runOnUiThread {
            if (args.on) {
                activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            } else {
                activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            }
            invoke.resolve()
        }
    }

    /**
     * Whether haex-vault may read and write the shared storage (spec 044 FR-039): "Zugriff auf alle
     * Dateien" from API 30 on, the storage permissions before.
     */
    @Command
    fun allFilesAccess(invoke: Invoke) {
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
        invoke.resolve(result)
    }

    /**
     * Opens the system's page for "Zugriff auf alle Dateien" (API 30 on): haex-vault's own page, else
     * the list of all apps where a system has no page per app. The person comes back by themselves;
     * the window checks again then (research R11). Before API 30 nothing opens (`opened` false) and
     * the core asks for the storage permission instead.
     */
    @Command
    fun requestAllFilesAccess(invoke: Invoke) {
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
     * Whether this system has a permission for the local network at all (spec 106 FR-024). The
     * system answers, not a version number: one that does not know the permission does not ask
     * for it either.
     */
    @Command
    fun localNetworkRequired(invoke: Invoke) {
        val required = try {
            activity.packageManager.getPermissionInfo(ACCESS_LOCAL_NETWORK, 0)
            true
        } catch (e: PackageManager.NameNotFoundException) {
            false
        }
        val result = JSObject()
        result.put("required", required)
        invoke.resolve(result)
    }

    /** Opens haex-vault's page in the system's settings, where a refused permission can be allowed. */
    @Command
    fun openAppSettings(invoke: Invoke) {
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

    /**
     * Runs a query of the address book on its own thread and answers with what it returns; an
     * error answers with the kind of failure only, never with a contact's data.
     */
    private fun contactsCall(invoke: Invoke, work: () -> JSObject) {
        contactsThread.execute {
            try {
                invoke.resolve(work())
            } catch (e: Exception) {
                invoke.reject(e.javaClass.simpleName)
            }
        }
    }

    private fun rows(rows: Any): JSObject {
        val result = JSObject()
        result.put("rows", rows)
        return result
    }

    /** The accounts of the phone's address book (spec 051). */
    @Command
    fun contactsAccounts(invoke: Invoke) = contactsCall(invoke) { rows(contacts.accounts()) }

    /** The next page of raw contacts, by id. */
    @Command
    fun contactsIndex(invoke: Invoke) = contactsCall(invoke) {
        val args = invoke.getArgs()
        rows(contacts.index(args.getLong("afterId"), args.getInt("limit").coerceIn(1, 1000)))
    }

    /** The data rows of at most 200 raw contacts. */
    @Command
    fun contactsRead(invoke: Invoke) = contactsCall(invoke) {
        val ids = invoke.getArgs().getJSONArray("ids")
        require(ids.length() <= 200) { "too many ids" }
        rows(contacts.read((0 until ids.length()).map { ids.getLong(it) }))
    }

    /** Applies at most 400 ops as one batch. */
    @Command
    fun contactsApply(invoke: Invoke) = contactsCall(invoke) {
        val ops = invoke.getArgs().getJSONArray("ops")
        require(ops.length() <= 400) { "too many ops" }
        JSObject.fromJSONObject(contacts.apply(ops))
    }

    /** The photo of a raw contact. */
    @Command
    fun contactsPhotoRead(invoke: Invoke) = contactsCall(invoke) {
        val result = JSObject()
        contacts.photo(invoke.getArgs().getLong("id"))?.let { result.put("jpegBase64", it) }
        result
    }

    /** Writes the photo of a raw contact; answers its version afterwards. */
    @Command
    fun contactsPhotoWrite(invoke: Invoke) = contactsCall(invoke) {
        val args = invoke.getArgs()
        val result = JSObject()
        contacts.writePhoto(args.getLong("id"), args.getString("jpegBase64") ?: "")?.let { result.put("version", it) }
        result
    }

    /** The groups of an account. */
    @Command
    fun contactsGroups(invoke: Invoke) = contactsCall(invoke) {
        val args = invoke.getArgs()
        rows(contacts.groups(args.getString("accountType") ?: "", args.getString("accountName") ?: ""))
    }
}
