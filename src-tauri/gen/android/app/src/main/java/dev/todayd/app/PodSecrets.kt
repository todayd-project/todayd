package dev.todayd.app

import android.app.Activity
import android.security.keystore.KeyGenParameterSpec
import android.util.Log
import android.security.keystore.KeyProperties
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

// The private pod's secrets on the phone (private.rs, `keychain`): Rust
// keeps each in a file, sealed here with AES-GCM under a key of the Android
// Keystore, made once and never leaving it. Called from Rust through JNI.
object PodSecrets {
  private const val ALIAS = "todayd-private-pod"
  private const val IV = 12

  @Synchronized
  private fun key(): SecretKey {
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (store.getKey(ALIAS, null) as SecretKey?)?.let { return it }
    val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
      .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
      .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
      .setKeySize(256)
      .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
      init(spec)
      generateKey()
    }
  }

  // The nonce, then the sealed bytes; the Keystore picks the nonce.
  @JvmStatic
  fun seal(data: ByteArray): ByteArray {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.ENCRYPT_MODE, key())
    return cipher.iv + cipher.doFinal(data)
  }

  @JvmStatic
  fun open(data: ByteArray): ByteArray {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data, 0, IV))
    return cipher.doFinal(data, IV, data.size - IV)
  }
}

// Scans a device's code for the private pod (private.rs, `private_pod_scan`)
// with Google's code scanner: its own screen, and no camera permission for
// the app. Answers `{code}`, or `{}` when I back out.
@TauriPlugin
class PodCodePlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun scan(invoke: Invoke) {
    // Logged whole: Tauri passes on a failure's message only.
    val failed = { e: Exception ->
      Log.e("todayd", "the private pod's code: the scanner failed", e)
      invoke.reject(e.message ?: e.toString())
    }
    try {
      val options = GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
      GmsBarcodeScanning.getClient(activity, options).startScan()
        .addOnSuccessListener { barcode -> invoke.resolve(JSObject().put("code", barcode.rawValue)) }
        .addOnCanceledListener { invoke.resolve(JSObject()) }
        .addOnFailureListener { e -> failed(e) }
    } catch (e: Exception) {
      failed(e)
    }
  }
}
