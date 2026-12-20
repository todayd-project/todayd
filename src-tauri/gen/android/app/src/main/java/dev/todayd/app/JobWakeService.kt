package dev.todayd.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import kotlin.concurrent.thread
import org.json.JSONObject

// A job's alarm (app-driven jobs, WAKE-5): Rust wakes the pod, waits for the
// runs it took up, syncs, and answers what to show (`wake_for_jobs` in
// notifications.rs). A wake and a run take longer than a receiver is given,
// so this runs as a foreground service, which an exact alarm may start with
// the app in the background; a quiet notification says so while it works.
// Alarms at the same minute share one wake: Rust runs one at a time, and
// shows each post once.
class JobWakeService : Service() {
  companion object {
    private const val WORKING_CHANNEL = "jobs-working"
    private const val WORKING_ID = 0x70bb

    fun start(context: Context, at: Long) {
      val intent = Intent(context, JobWakeService::class.java).putExtra("at", at)
      try {
        if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent) else context.startService(intent)
      } catch (e: Exception) {
        // Not allowed from here (no exact alarm granted): the job still runs
        // on the pod, at its next session; nothing is shown.
        Log.w("todayd", "A job's wake couldn't start: $e")
      }
    }
  }

  private var running = 0

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val shown = getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= 26) {
      val channel = NotificationChannel(WORKING_CHANNEL, "A job running", NotificationManager.IMPORTANCE_MIN)
      channel.description = "While the pod runs a job of the agent"
      shown.createNotificationChannel(channel)
    }
    val working = NotificationCompat.Builder(this, WORKING_CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_todayd)
      .setContentTitle("Running a job")
      .setPriority(NotificationCompat.PRIORITY_MIN)
      .setSilent(true)
      .build()
    val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
    ServiceCompat.startForeground(this, WORKING_ID, working, type)
    val at = intent?.getLongExtra("at", System.currentTimeMillis()) ?: System.currentTimeMillis()
    synchronized(this) { running++ }
    thread {
      try {
        val answer = JSONObject(Native.wakeForJobs(this, at))
        ReminderAlarms.apply(this, answer.optString("plan"))
        val posts = answer.optJSONArray("posts")
        for (i in 0 until (posts?.length() ?: 0)) ReminderAlarms.showPost(this, posts!!.getJSONObject(i))
      } catch (e: Throwable) {
        Log.w("todayd", "A job's wake failed: $e")
      } finally {
        val last = synchronized(this) { --running == 0 }
        if (last) stopSelf()
      }
    }
    return START_NOT_STICKY
  }

  // Android ends a data sync that runs too long: the pod goes on alone.
  override fun onTimeout(startId: Int, fgsType: Int) {
    stopSelf()
  }
}
