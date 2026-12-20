package dev.todayd.app

import android.app.Activity
import android.content.Context
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin

// Rust called with no window: a reminder's button, a restart and a job's
// wake (ReminderAlarms.kt, JobWakeService.kt; notifications.rs). The library loads once per process,
// and the TLS verifier gets the app's context, as MainActivity does.
object Native {
  private var loaded = false

  @Synchronized
  private fun load(context: Context) {
    if (loaded) return
    System.loadLibrary("todayd_lib")
    initTls(context.applicationContext)
    initSecrets(dir(context))
    loaded = true
  }

  // The app's config folder, as Tauri's path plugin gives it.
  private fun dir(context: Context): String = context.dataDir.absolutePath

  // The plan's JSON after the button `what` (done, hour, tomorrow) on the reminder.
  fun button(context: Context, journal: String, list: String, line: String, what: String): String {
    load(context)
    return act(dir(context), journal, list, line, what)
  }

  // A job's alarm at `at` (ms): the pod woken, and `{plan, posts}` to show.
  fun wakeForJobs(context: Context, at: Long): String {
    load(context)
    return wakeJobs(dir(context), at)
  }

  // A reminder's alarm: its entry on today in `journal`, synced; the plan.
  fun reminded(context: Context, journal: String): String {
    load(context)
    return remindJni(dir(context), journal)
  }

  fun afterRestart(context: Context): String {
    load(context)
    return replan(dir(context))
  }

  private external fun initTls(context: Context)
  private external fun initSecrets(dir: String)
  private external fun act(dir: String, journal: String, list: String, line: String, what: String): String
  private external fun replan(dir: String): String
  private external fun wakeJobs(dir: String, at: Long): String
  private external fun remindJni(dir: String, journal: String): String
}

@InvokeArg
class ApplyArgs {
  lateinit var plan: String
}

// The app's own plugin (notifications.rs, `alarms_plugin`): the plan from a
// reconcile while the page is up.
@TauriPlugin
class ReminderAlarmsPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun apply(invoke: Invoke) {
    val args = invoke.parseArgs(ApplyArgs::class.java)
    ReminderAlarms.apply(activity.applicationContext, args.plan)
    invoke.resolve()
  }
}
