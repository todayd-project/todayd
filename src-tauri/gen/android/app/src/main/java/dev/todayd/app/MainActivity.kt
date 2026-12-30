package dev.todayd.app

import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import java.io.File
import org.json.JSONArray
import org.json.JSONObject
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

class MainActivity : TauriActivity() {
  // Android's word that the default network changed (a tunnel's end, Wi-Fi
  // to mobile and back): Rust makes its connections to the pod again
  // (pod.rs, `network_changed`). Nothing is shown for it. The first word
  // comes as the callback is registered and says only what the network
  // is: passed over.
  private val network = object : ConnectivityManager.NetworkCallback() {
    private var first = true

    override fun onAvailable(network: Network) {
      if (first) {
        first = false
        return
      }
      networkChangedNow()
    }
  }

  // The app's text is sized by Todayd's own setting and nothing else. A
  // web view multiplies every size by the phone's font scale (Settings,
  // Display, Font size) unless told its zoom: when that scale changes,
  // as it can with a system update (found 2026-12-22), the whole app
  // grows or shrinks with no change of its own.
  override fun onWebViewCreate(webView: WebView) {
    webView.settings.textZoom = 100
    // Nor by two fingers, which enlarged the whole page (`holdScale`, src/device.ts).
    webView.settings.setSupportZoom(false)
    webView.addJavascriptInterface(Bars(), "TodaydBars")
  }

  // The room the page is kept clear of, behind the system's bars, is the
  // window's own: it took the phone's dark or light, so a light page on a
  // dark phone stood between two black bands (seen 2026-12-25, when a new
  // install became light whatever the phone). The page says its colour and
  // whether it is dark (`src/prefs.ts`), and the bars' icons follow. It
  // can do nothing else through this.
  inner class Bars {
    @JavascriptInterface
    fun set(color: String, dark: Boolean) {
      val parsed = try {
        android.graphics.Color.parseColor(color)
      } catch (e: IllegalArgumentException) {
        return
      }
      runOnUiThread {
        val content = findViewById<View>(android.R.id.content)
        content.setBackgroundColor(parsed)
        val bars = WindowInsetsControllerCompat(window, content)
        bars.isAppearanceLightStatusBars = !dark
        bars.isAppearanceLightNavigationBars = !dark
      }
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    System.loadLibrary("todayd_lib")
    initTls(applicationContext)
    initSecrets(dataDir.absolutePath)
    try {
      getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
    } catch (e: Exception) {
      android.util.Log.w("todayd", "The network's changes aren't told: $e")
    }
    // Android draws the app under its bars and keyboard: keep the page clear of them.
    ViewCompat.setOnApplyWindowInsetsListener(findViewById<View>(android.R.id.content)) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
    // A tap on a reminder's notification that started the app; not again
    // when Android makes the activity anew with the same intent.
    if (savedInstanceState == null) {
      passTap(intent)
      passShare(intent)
    }
  }

  override fun onDestroy() {
    try {
      getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
    } catch (e: Exception) {
      // Never registered.
    }
    super.onDestroy()
  }

  // A tap on a reminder's notification while the app runs (launchMode singleTask).
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    passTap(intent)
    passShare(intent)
  }

  // Shared from another app (share.rs): its text and images. A shared image
  // is a content address only this activity may read, and only for now, so
  // its bytes are copied into the cache, the last share's copies cleared.
  private fun passShare(intent: Intent?) {
    val action = intent?.action ?: return
    if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) return
    val uris = mutableListOf<Uri>()
    if (action == Intent.ACTION_SEND) {
      streamOf(intent)?.let { uris.add(it) }
    } else {
      streamsOf(intent)?.let { uris.addAll(it) }
    }
    val dir = File(cacheDir, "shared")
    dir.deleteRecursively()
    dir.mkdirs()
    val files = JSONArray()
    uris.forEachIndexed { i, uri ->
      try {
        val name = nameOf(uri) ?: "shared-$i"
        val file = File(dir, "$i-" + name.replace('/', '_'))
        contentResolver.openInputStream(uri)?.use { input -> file.outputStream().use { input.copyTo(it) } }
        if (file.length() > 0) files.put(file.absolutePath)
      } catch (e: Exception) {
        android.util.Log.w("todayd", "A shared file couldn't be read: $e")
      }
    }
    val share = JSONObject()
    intent.getStringExtra(Intent.EXTRA_TEXT)?.let { share.put("text", it) }
    intent.getStringExtra(Intent.EXTRA_SUBJECT)?.let { share.put("subject", it) }
    share.put("files", files)
    sharedContent(share.toString())
    // Handled: a new activity made with the same intent doesn't add it again.
    intent.action = Intent.ACTION_MAIN
  }

  @Suppress("DEPRECATION")
  private fun streamOf(intent: Intent): Uri? =
    if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
    else intent.getParcelableExtra(Intent.EXTRA_STREAM)

  @Suppress("DEPRECATION")
  private fun streamsOf(intent: Intent): List<Uri>? =
    if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
    else intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)

  // The shared file's name, as the sending app gives it.
  private fun nameOf(uri: Uri): String? =
    contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
      if (c.moveToFirst()) c.getString(0) else null
    }

  // The notification plugin puts the notification's JSON in the intent that
  // opens the app; Rust takes the tap from it (notifications.rs).
  private fun passTap(intent: Intent?) {
    intent?.getStringExtra("LocalNotficationObject")?.let { notificationTapped(it) }
  }

  private external fun initTls(context: Context)
  // The private pod's secrets, sealed by PodSecrets (private.rs), in the config folder.
  private external fun initSecrets(dir: String)
  private external fun notificationTapped(notification: String)
  private external fun sharedContent(json: String)
  private external fun networkChangedNow()
}
