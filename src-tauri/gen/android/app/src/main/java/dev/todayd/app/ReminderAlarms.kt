package dev.todayd.app

import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import app.tauri.notification.TimedNotificationPublisher
import kotlin.concurrent.thread
import org.json.JSONObject

// The reminders' alarms and notifications (notifications.rs, epic watch.md).
// Rust makes the plan (what to cancel, what to schedule, which shown ones to
// keep) and this carries it out: alarms by AlarmManager, and at an alarm a
// notification with Done, Snooze 1 hour and Tomorrow 9:00, which a paired
// watch shows too. A button changes the list by Rust with no window
// (ReminderActionReceiver), the app running or not.
object ReminderAlarms {
  const val CHANNEL = "reminders"
  private const val DUE = "dev.todayd.app.REMINDER_DUE"
  private const val ACT = "dev.todayd.app.REMINDER_ACT."
  private val BUTTONS = listOf("done" to "Done", "hour" to "1 hour", "tomorrow" to "Tomorrow 9:00")

  fun apply(context: Context, json: String) {
    if (json.isEmpty()) return
    val plan = JSONObject(json)
    val alarms = context.getSystemService(AlarmManager::class.java)
    val cancel = plan.optJSONArray("cancel")
    for (i in 0 until (cancel?.length() ?: 0)) {
      val id = cancel!!.getInt(i)
      dueIntent(context, id, null, PendingIntent.FLAG_NO_CREATE)?.let { alarms.cancel(it); it.cancel() }
      // Set by the notification plugin, before the watch epic.
      PendingIntent.getBroadcast(
        context, id, Intent(context, TimedNotificationPublisher::class.java),
        PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_MUTABLE
      )?.let { alarms.cancel(it); it.cancel() }
    }
    val schedule = plan.optJSONArray("schedule")
    for (i in 0 until (schedule?.length() ?: 0)) {
      val alarm = schedule!!.getJSONObject(i)
      val due = dueIntent(context, alarm.getInt("id"), alarm.toString(), PendingIntent.FLAG_UPDATE_CURRENT)!!
      val at = alarm.getLong("at")
      if (Build.VERSION.SDK_INT >= 31 && !alarms.canScheduleExactAlarms()) {
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, due)
      } else {
        alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, due)
      }
    }
    // A shown reminder no longer open (ticked here or elsewhere) goes.
    val keep = plan.optJSONArray("keep")?.let { k -> (0 until k.length()).map { k.getInt(it) }.toSet() } ?: emptySet()
    val shown = context.getSystemService(NotificationManager::class.java)
    for (n in shown.activeNotifications) {
      if (Build.VERSION.SDK_INT >= 26 && n.notification.channelId == CHANNEL && n.id !in keep) shown.cancel(n.tag, n.id)
    }
  }

  // A job's post that a wake brought (JobWakeService): its first line, the
  // next under it; a tap opens today at it.
  fun showPost(context: Context, post: JSONObject) {
    val shown = context.getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= 26) {
      val channel = NotificationChannel(JOBS_CHANNEL, "Jobs", NotificationManager.IMPORTANCE_DEFAULT)
      channel.description = "What a job of the agent posted"
      shown.createNotificationChannel(channel)
    }
    val id = post.getInt("id")
    val open = Intent(context, MainActivity::class.java)
      .putExtra("LocalNotficationObject", post.getString("tap"))
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    val builder = NotificationCompat.Builder(context, JOBS_CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_todayd)
      .setContentTitle(post.getString("title"))
      .setContentText(post.getString("text"))
      .setStyle(NotificationCompat.BigTextStyle().bigText(post.getString("text")))
      .setAutoCancel(true)
      .setContentIntent(PendingIntent.getActivity(context, id, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
    shown.notify(id, builder.build())
  }

  const val JOBS_CHANNEL = "jobs"

  private fun dueIntent(context: Context, id: Int, alarm: String?, flags: Int): PendingIntent? {
    val intent = Intent(context, ReminderDueReceiver::class.java).setAction(DUE)
    alarm?.let { intent.putExtra("alarm", it) }
    return PendingIntent.getBroadcast(context, id, intent, flags or PendingIntent.FLAG_IMMUTABLE)
  }

  // The notification at an alarm: a tap opens the reminder's list
  // (MainActivity hands the tap to Rust); a reminder, not a job, has buttons.
  fun show(context: Context, alarm: JSONObject) {
    val shown = context.getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= 26) {
      // As the notification plugin made it: High, shown over what's on the screen.
      val channel = NotificationChannel(CHANNEL, "Reminders", NotificationManager.IMPORTANCE_HIGH)
      channel.description = "A reminder at its time"
      channel.enableVibration(true)
      shown.createNotificationChannel(channel)
    }
    val id = alarm.getInt("id")
    val open = Intent(context, MainActivity::class.java)
      .putExtra("LocalNotficationObject", alarm.getString("tap"))
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    val builder = NotificationCompat.Builder(context, CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_todayd)
      .setContentTitle(alarm.getString("title"))
      .setContentText(alarm.getString("body"))
      .setWhen(alarm.getLong("at"))
      .setShowWhen(true)
      .setAutoCancel(true)
      .setCategory(NotificationCompat.CATEGORY_REMINDER)
      .setPriority(NotificationCompat.PRIORITY_HIGH)
      .setContentIntent(PendingIntent.getActivity(context, id, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
    alarm.optJSONObject("target")?.let { target ->
      for ((what, title) in BUTTONS) {
        val act = Intent(context, ReminderActionReceiver::class.java)
          .setAction(ACT + what)
          .putExtra("id", id)
          .putExtra("journal", target.getString("journal"))
          .putExtra("list", target.getString("list"))
          .putExtra("line", target.getString("line"))
          .putExtra("what", what)
        val pending = PendingIntent.getBroadcast(context, id, act, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        builder.addAction(R.drawable.ic_stat_todayd, title, pending)
      }
    }
    shown.notify(id, builder.build())
  }
}

// An alarm: the reminder's notification; for a job, the pod woken by a
// foreground service (JobWakeService), which shows what it posted.
class ReminderDueReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val alarm = intent.getStringExtra("alarm") ?: return
    val parsed = JSONObject(alarm)
    if (parsed.optBoolean("job")) {
      JobWakeService.start(context, parsed.getLong("at"))
      return
    }
    ReminderAlarms.show(context, parsed)
    // Its entry on today, written here and synced (app-driven jobs, WAKE-7):
    // a private pod is asleep at most times.
    val journal = parsed.optJSONObject("target")?.optString("journal") ?: return
    val done = goAsync()
    thread {
      try {
        ReminderAlarms.apply(context, Native.reminded(context, journal))
      } catch (e: Throwable) {
        Log.w("todayd", "A reminder's entry failed: $e")
      } finally {
        done.finish()
      }
    }
  }
}

// Done, 1 hour or Tomorrow 9:00, tapped on the phone or a watch: Rust changes
// the list, syncs the journal and answers the plan, carried out here.
class ReminderActionReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val id = intent.getIntExtra("id", 0)
    // The notification goes at once, whatever happens next.
    context.getSystemService(android.app.NotificationManager::class.java).cancel(id)
    val journal = intent.getStringExtra("journal") ?: return
    val list = intent.getStringExtra("list") ?: return
    val line = intent.getStringExtra("line") ?: return
    val what = intent.getStringExtra("what") ?: return
    val done = goAsync()
    thread {
      try {
        ReminderAlarms.apply(context, Native.button(context, journal, list, line, what))
      } catch (e: Throwable) {
        Log.w("todayd", "A reminder's button failed: $e")
      } finally {
        done.finish()
      }
    }
  }
}

// A restart drops every alarm, and an update may: all scheduled again.
class ReminderRestartReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
    val done = goAsync()
    thread {
      try {
        ReminderAlarms.apply(context, Native.afterRestart(context))
      } catch (e: Throwable) {
        Log.w("todayd", "The reminders' alarms couldn't be set again: $e")
      } finally {
        done.finish()
      }
    }
  }
}
