package dev.karas.stay

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import com.facebook.react.ReactApplication
import com.facebook.react.ReactInstanceEventListener
import com.facebook.react.bridge.Arguments
import com.facebook.react.bridge.ReactContext
import com.facebook.react.jstasks.HeadlessJsTaskConfig
import com.facebook.react.jstasks.HeadlessJsTaskContext

private const val TAG = "KarasStay"
private const val ID = 1
private const val ON = "on"

/** Keeps the app connected while nobody looks at it. Its task never ends by itself: for as long as
 * there is one, React Native's timers go on in the background. */
class StayService : Service() {
  private var react: ReactContext? = null
  private var task: Int? = null
  private var text: String? = null

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    running = this
    intent?.getStringExtra("text")?.let { text = it }
    val type =
      if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING else 0
    try {
      ServiceCompat.startForeground(this, ID, notification(), type)
    } catch (error: Exception) {
      // Android may not let it start from the background. It is started again with the app.
      Log.w(TAG, "can't stay connected", error)
      stopSelf()
      return START_NOT_STICKY
    }
    begin()
    return START_STICKY
  }

  private fun begin() {
    val host = (application as ReactApplication).reactHost ?: return
    val now = host.currentReactContext
    if (now != null) return begin(now)
    // Android started the app again for this service alone.
    host.addReactInstanceEventListener(object : ReactInstanceEventListener {
      override fun onReactContextInitialized(context: ReactContext) {
        host.removeReactInstanceEventListener(this)
        if (running === this@StayService) begin(context)
      }
    })
    host.start()
  }

  private fun begin(context: ReactContext) {
    if (react === context && task != null) return
    react = context
    val config = HeadlessJsTaskConfig("KarasStay", Arguments.createMap(), 0, true)
    task = HeadlessJsTaskContext.getInstance(context).startTask(config)
  }

  private fun notification(): Notification {
    channels(this)
    return NotificationCompat.Builder(this, STAY)
      .setSmallIcon(R.drawable.karas_feather)
      .setContentTitle(applicationInfo.loadLabel(packageManager))
      .setContentText(text ?: getString(R.string.stay_text))
      .setContentIntent(open(this, null))
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .setOngoing(true)
      .setShowWhen(false)
      .build()
  }

  override fun onDestroy() {
    if (running === this) running = null
    val (context, id) = react to task
    if (context != null && id != null) {
      val tasks = HeadlessJsTaskContext.getInstance(context)
      if (tasks.isTaskRunning(id)) tasks.finishTask(id)
    }
    super.onDestroy()
  }

  companion object {
    private var running: StayService? = null

    private fun kept(context: Context) = context.getSharedPreferences("stay", Context.MODE_PRIVATE)

    fun isWanted(context: Context) = kept(context).getBoolean(ON, false)

    fun start(context: Context, text: String?) {
      kept(context).edit { putBoolean(ON, true) }
      val service = running
      if (service != null) {
        if (text != null && text != service.text) {
          service.text = text
          manager(context).notify(ID, service.notification())
        }
        return
      }
      try {
        ContextCompat.startForegroundService(
          context,
          Intent(context, StayService::class.java).putExtra("text", text)
        )
      } catch (error: Exception) {
        Log.w(TAG, "can't stay connected", error)
      }
    }

    fun stop(context: Context) {
      kept(context).edit { putBoolean(ON, false) }
      context.stopService(Intent(context, StayService::class.java))
    }
  }
}

/** Stays connected again after the phone was restarted or the app was updated. */
class StartReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val expected = setOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)
    if (intent.action in expected && StayService.isWanted(context)) StayService.start(context, null)
  }
}

/** Opens the app, at `url` if there is one. */
internal fun open(context: Context, url: String?): PendingIntent {
  val intent = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: Intent()
  if (url != null) {
    intent.setAction(Intent.ACTION_VIEW).setData(android.net.Uri.parse(url))
  }
  intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
  val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
  return PendingIntent.getActivity(context, 0, intent, flags)
}
