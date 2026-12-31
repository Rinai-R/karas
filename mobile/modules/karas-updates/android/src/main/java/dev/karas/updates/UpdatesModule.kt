package dev.karas.updates

import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import androidx.core.os.bundleOf
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.functions.Coroutine
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class UpdatesProvider : FileProvider()

class UpdatesModule : Module() {
  private val context: Context
    get() = appContext.reactContext ?: throw Exceptions.ReactContextLost()
  private val folder
    get() = File(context.cacheDir, "updates")

  /** The only download that may go on. */
  @Volatile private var run = 0
  @Volatile private var download: Download? = null

  override fun definition() = ModuleDefinition {
    Name("KarasUpdates")
    Events("progress")

    AsyncFunction("ask") Coroutine { url: String -> withContext(Dispatchers.IO) { ask(url) } }
    AsyncFunction("fetch") Coroutine { run: Int, url: String, size: Long, sha256: String, version: String ->
      withContext(Dispatchers.IO) { fetch(run, url, size, sha256, version) }
    }
    Function("clear") { run: Int ->
      stop(run)
      folder.deleteRecursively()
    }

    Function("isAllowed") {
      // Before Android 8 it is one setting for all apps, which the installer itself leads to.
      Build.VERSION.SDK_INT < 26 || context.packageManager.canRequestPackageInstalls()
    }
    Function("askAllowed") {
      val app = Uri.parse("package:${context.packageName}")
      appContext.throwingActivity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, app))
    }
    Function("install") { path: String ->
      val apk = FileProvider.getUriForFile(context, "${context.packageName}.updates", File(path))
      context.startActivity(
        Intent(Intent.ACTION_VIEW)
          .setDataAndType(apk, "application/vnd.android.package-archive")
          // In a task of its own it is still there to say so once this app was replaced.
          .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
      )
    }

    OnDestroy { stop(-1) }
  }

  private fun stop(next: Int) {
    run = next
    download?.interrupt()
  }

  private fun fetch(run: Int, url: String, size: Long, sha256: String, version: String): String {
    folder.mkdirs()
    // Installing it takes the room once more.
    if (folder.usableSpace < 2 * size) throw Refused("ROOM", "$size bytes don't fit twice")
    val file = File(folder, "Karas-$run.apk")
    try {
      Download(url, size, sha256) { run == this.run }.also { download = it }.into(file) { got ->
        sendEvent("progress", bundleOf("run" to run, "got" to got.toDouble()))
      }
      check(file, version)
      return file.path
    } catch (error: Throwable) {
      file.delete()
      throw error
    }
  }

  /** Android would refuse the wrong ones as well, but only after asking, and without saying why. */
  private fun check(file: File, version: String) {
    // The newer GET_SIGNING_CERTIFICATES gives nothing for a file on Android 9.
    @Suppress("DEPRECATION") val signatures = PackageManager.GET_SIGNATURES
    @Suppress("DEPRECATION") fun signers(app: PackageInfo) = app.signatures.orEmpty().toSet()
    val packages = context.packageManager
    val own = packages.getPackageInfo(context.packageName, signatures)
    val new = packages.getPackageArchiveInfo(file.path, signatures)
      ?: throw Refused("WRONG", "it isn't an app")
    if (new.packageName != own.packageName) throw Refused("FOREIGN", "it is ${new.packageName}")
    if (signers(new).isEmpty() || signers(new) != signers(own)) {
      throw Refused("FOREIGN", "somebody else signed it")
    }
    if (new.versionName != version) throw Refused("VERSION", "it is version ${new.versionName}")
  }
}
