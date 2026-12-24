package dev.syncmax.syncmax

import android.content.Context

/**
 * The Rust library, as Kotlin sees it. Dart loads the same library for the
 * UI, but only `System.loadLibrary` runs its JNI_OnLoad, which Rust needs
 * to call back into [SafBridge]. So [load] runs before anything touches a
 * SAF folder: in the activity, and in background jobs.
 */
object Native {
    @Volatile private var loaded = false

    @Synchronized
    fun load(ctx: Context) {
        if (loaded) return
        SafBridge.init(ctx)
        System.loadLibrary("syncmax_bridge")
        loaded = true
    }

    /** The Fs conformance suite on SAF, in a new folder inside `tree`. */
    @JvmStatic
    external fun selftest(tree: String): String

    /** What the phone is on now, for the folders' rules (D29); bits as in
     *  [Conditions]. Opens the home if nothing has yet. */
    @JvmStatic
    external fun setConditions(home: String, bits: Int)

    /** One background sync of the home at `home`; a one-line report, or
     *  "error: ..." (Rust never throws across JNI). Blocks: call it off the
     *  main thread. */
    @JvmStatic
    external fun syncOnce(home: String, budgetSecs: Int, connectSecs: Int): String

    /** The news since the last call (G5): tag, title and text of each, one
     *  after the other. Null if it could not be read; Rust logged why. */
    @JvmStatic
    external fun newNotices(home: String): Array<String>?
}
