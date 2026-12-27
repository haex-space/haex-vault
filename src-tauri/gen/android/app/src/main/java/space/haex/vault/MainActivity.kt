package space.haex.vault

import android.content.Intent
import android.os.Bundle
import android.system.Os
import android.util.Log
import android.view.KeyEvent
import androidx.activity.enableEdgeToEdge
import androidx.webkit.ProxyConfig
import androidx.webkit.ProxyController
import androidx.webkit.WebViewFeature

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // Spec 043: Rust and SQLite put temporary files under TMPDIR and fall back to
    // /data/local/tmp, which an app cannot write. Set before super.onCreate starts the Rust side,
    // while no other thread reads the environment.
    Os.setenv("TMPDIR", cacheDir.absolutePath, true)
    enableEdgeToEdge()
    keepWebViewFromGoogle()
    mailLinkAsView(intent)
    super.onCreate(savedInstanceState)
  }

  // The WebView asks Google's autofill service about every form it shows, and has no setting against
  // it. Requests to Google go to a local port where nothing listens; all others stay direct.
  private fun keepWebViewFromGoogle() {
    if (!WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE_REVERSE_BYPASS)) {
      Log.w("HaexVault", "this WebView cannot keep its own requests from Google")
      return
    }
    val proxy = ProxyConfig.Builder().addProxyRule("127.0.0.1:9").setReverseBypassEnabled(true)
    for (host in listOf("googleapis.com", "google.com", "gstatic.com")) {
      proxy.addBypassRule(host).addBypassRule("*.$host")
    }
    ProxyController.getInstance().setProxyOverride(proxy.build(), Runnable::run) {}
  }

  override fun onNewIntent(intent: Intent) {
    mailLinkAsView(intent)
    super.onNewIntent(intent)
  }

  // Spec 063: apps write a mail with ACTION_SENDTO, but the deep-link plugin only reads
  // ACTION_VIEW. The link is the same, so the plugin gets it as a view of the mailto: address.
  private fun mailLinkAsView(intent: Intent?) {
    if (intent?.action == Intent.ACTION_SENDTO && intent.data?.scheme == "mailto") {
      intent.action = Intent.ACTION_VIEW
    }
  }

  // WebView can consume an injected KEYCODE_BACK before Android dispatches it through the
  // OnBackPressedDispatcher. Forward it there so Tauri's app back-button listener also handles
  // hardware back presses consistently with the system gesture.
  override fun dispatchKeyEvent(event: KeyEvent): Boolean {
    if (event.keyCode == KeyEvent.KEYCODE_BACK && event.action == KeyEvent.ACTION_DOWN) {
      onBackPressedDispatcher.onBackPressed()
      return true
    }
    return super.dispatchKeyEvent(event)
  }
}
