package dev.syncmax.syncmax

import android.content.Intent
import android.content.pm.ApplicationInfo
import android.os.Bundle
import android.provider.DocumentsContract
import android.util.Log
import io.flutter.embedding.android.FlutterActivity

class MainActivity : FlutterActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Native.load(this)
        val debuggable = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
        if (debuggable && intent?.getBooleanExtra(SELFTEST_EXTRA, false) == true) {
            pickSelftestFolder(intent.getStringExtra(SELFTEST_START))
        }
    }

    /**
     * Debug builds only: pick a folder, then run the Fs conformance suite
     * on it through SAF. Start with
     * `adb shell am start -n dev.syncmax.syncmax/.MainActivity --ez syncmax.selftest true
     *  --es syncmax.selftest.start primary:SyncmaxTest`; the result goes to
     * logcat under the tag "syncmax".
     */
    @Suppress("DEPRECATION")
    private fun pickSelftestFolder(start: String?) {
        val pick = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        if (start != null) {
            pick.putExtra(
                DocumentsContract.EXTRA_INITIAL_URI,
                DocumentsContract.buildDocumentUri(SafBridge.PROVIDER, start),
            )
        }
        startActivityForResult(pick, SELFTEST_REQUEST)
    }

    @Deprecated("FlutterActivity still routes results through this")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != SELFTEST_REQUEST) {
            @Suppress("DEPRECATION")
            super.onActivityResult(requestCode, resultCode, data)
            return
        }
        val tree = data?.data
        if (resultCode != RESULT_OK || tree == null) {
            Log.w(TAG, "selftest: no folder picked")
            return
        }
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        contentResolver.takePersistableUriPermission(tree, flags)
        Thread {
            // Rust logs the report too; this line says the call returned.
            Log.i(TAG, "selftest returned: " + Native.selftest(tree.toString()))
        }.start()
    }

    companion object {
        const val TAG = "syncmax"
        const val SELFTEST_EXTRA = "syncmax.selftest"
        const val SELFTEST_START = "syncmax.selftest.start"
        const val SELFTEST_REQUEST = 7301
    }
}
