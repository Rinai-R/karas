package dev.karas.stay

import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.functions.Queues
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import expo.modules.kotlin.records.Field
import expo.modules.kotlin.records.Record
import java.util.Locale

internal const val STAY = "stay"
private const val WAITS = "waits"
private const val DONE = "done"
private const val NOTICE = 2
private const val LANGUAGE = "language"

internal fun kept(context: Context) = context.getSharedPreferences("stay", Context.MODE_PRIVATE)

/** Has its texts in the language the app is set to, which may not be the phone's. */
internal fun worded(context: Context): Context {
  val language = kept(context).getString(LANGUAGE, null)
  if (language.isNullOrEmpty()) return context
  val config = Configuration(context.resources.configuration)
  config.setLocale(Locale.forLanguageTag(language))
  return context.createConfigurationContext(config)
}

internal fun manager(context: Context): NotificationManager =
  context.getSystemService(NotificationManager::class.java)

internal fun channels(context: Context) {
  if (Build.VERSION.SDK_INT < 26) return
  val words = worded(context)
  val channels = listOf(
    Triple(STAY, R.string.stay_channel, NotificationManager.IMPORTANCE_MIN),
    Triple(WAITS, R.string.waits_channel, NotificationManager.IMPORTANCE_HIGH),
    Triple(DONE, R.string.done_channel, NotificationManager.IMPORTANCE_DEFAULT)
  )
  manager(context).createNotificationChannels(
    channels.map { (id, name, importance) ->
      NotificationChannel(id, words.getString(name), importance).apply {
        setShowBadge(id != STAY)
      }
    }
  )
}

internal class Notice : Record {
  /** Replaces the notice with the same one. */
  @Field val key: String = ""
  @Field val title: String = ""
  @Field val text: String = ""
  @Field val computer: String = ""
  @Field val url: String = ""
  @Field val waits: Boolean = false
  /** It only says more about what was told before. */
  @Field val quiet: Boolean = false
}

class StayModule : Module() {
  private val context: Context
    get() = appContext.reactContext ?: throw Exceptions.ReactContextLost()

  override fun definition() = ModuleDefinition {
    Name("KarasStay")

    AsyncFunction("start") { text: String -> StayService.start(context, text) }.runOnQueue(Queues.MAIN)
    AsyncFunction("stop") { StayService.stop(context) }.runOnQueue(Queues.MAIN)
    Function("speak") { language: String -> kept(context).edit { putString(LANGUAGE, language) } }

    Function("isAllowed") { NotificationManagerCompat.from(context).areNotificationsEnabled() }
    Function("notify") { notice: Notice -> show(notice) }
    Function("cancel") { key: String -> manager(context).cancel(key, NOTICE) }
    Function("clear") {
      val manager = manager(context)
      manager.activeNotifications.filter { it.id == NOTICE }.forEach { manager.cancel(it.tag, NOTICE) }
    }

    Function("openSettings") {
      launch(
        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
          .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
      )
    }
    Function("isUnrestricted") {
      context.getSystemService(PowerManager::class.java)
        .isIgnoringBatteryOptimizations(context.packageName)
    }
    @SuppressLint("BatteryLife")
    Function("askUnrestricted") {
      val app = Uri.parse("package:${context.packageName}")
      launch(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, app))
    }
  }

  private fun launch(intent: Intent) =
    context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))

  @SuppressLint("MissingPermission")
  private fun show(notice: Notice) {
    channels(context)
    val shown = NotificationCompat.Builder(context, if (notice.waits) WAITS else DONE)
      .setSmallIcon(R.drawable.karas_feather)
      .setContentTitle(notice.title)
      .setContentText(notice.text)
      .setStyle(NotificationCompat.BigTextStyle().bigText(notice.text))
      .setSubText(notice.computer.ifEmpty { null })
      .setContentIntent(open(context, notice.url))
      .setAutoCancel(true)
      .setOnlyAlertOnce(notice.quiet)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setCategory(NotificationCompat.CATEGORY_MESSAGE)
      .setPriority(
        if (notice.waits) NotificationCompat.PRIORITY_HIGH else NotificationCompat.PRIORITY_DEFAULT
      )
      .build()
    // Does nothing if notifications aren't allowed.
    manager(context).notify(notice.key, NOTICE, shown)
  }
}
