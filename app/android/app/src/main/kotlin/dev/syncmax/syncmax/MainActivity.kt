package dev.syncmax.syncmax

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ApplicationInfo
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.Log
import androidx.core.content.FileProvider
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileNotFoundException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : FlutterActivity() {
    /** The Dart call waiting for the folder picker. */
    private var pendingPick: MethodChannel.Result? = null

    /** The Dart call waiting for the file picker (Add files, D34). */
    private var pendingFiles: MethodChannel.Result? = null

    /** Where the camera app writes the photo being taken (D41). */
    private var photo: Uri? = null

    /** The Dart call waiting for the notification permission (G5). */
    private var pendingAsk: MethodChannel.Result? = null

    /** The Dart call waiting for a place to save a text file (G10), and
     *  the text. */
    private var pendingSave: Pair<MethodChannel.Result, String>? = null

    /** Files shared to Syncmax and not yet saved or dropped (D35). The
     *  share's read grant lasts while this activity lives. */
    private var shared: List<Uri> = emptyList()

    /** To tell Dart about a share that arrives while Syncmax runs. */
    private var channel: MethodChannel? = null

    /** Reports network and power changes to Rust while the app lives (D29). */
    private var conditions: AutoCloseable? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Native.load(this)
        conditions = Conditions.watch(this, SyncJobs.home(this))
        photo = savedInstanceState?.getString(PHOTO_STATE)?.let(Uri::parse)
        keepShare(intent)
        val debuggable = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
        if (debuggable && intent?.getBooleanExtra(SELFTEST_EXTRA, false) == true) {
            pickTree(SELFTEST_REQUEST, intent.getStringExtra(SELFTEST_START))
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        photo?.let { outState.putString(PHOTO_STATE, it.toString()) }
    }

    /** What `AndroidHost` in `lib/src/host.dart` calls. */
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        Native.load(this)
        val ch = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL)
        channel = ch
        ch.setMethodCallHandler { call, result ->
            when (call.method) {
                "homeDir" -> result.success(SyncJobs.home(this))
                "deviceName" -> result.success(deviceName())
                "pickTree" -> {
                    if (pendingPick != null) {
                        result.error("busy", "a folder picker is already open", null)
                    } else {
                        pendingPick = result
                        pickTree(PICK_REQUEST, pickerStart())
                    }
                }
                "pickFiles" -> {
                    if (pendingFiles != null) {
                        result.error("busy", "a file picker is already open", null)
                    } else {
                        pendingFiles = result
                        pickFiles(call.argument<String>("from")!!)
                    }
                }
                "sharedNames" -> result.success(shared.map(::displayName))
                "takeShared" -> {
                    val uris = shared
                    shared = emptyList()
                    openAll(uris, result)
                }
                "dropShared" -> {
                    forgetPhotos(shared)
                    shared = emptyList()
                    result.success(null)
                }
                "grantedTrees" -> result.success(
                    contentResolver.persistedUriPermissions
                        .filter { it.isReadPermission && it.isWritePermission }
                        .map { it.uri.toString() },
                )
                "schedulePeriodic" -> {
                    SyncJobs.schedulePeriodic(this, JobRules.from(call))
                    result.success(null)
                }
                "syncNow" -> {
                    SyncJobs.syncNow(this, JobRules.from(call))
                    result.success(null)
                }
                "openDocument" -> openDocument(
                    call.argument<String>("tree")!!,
                    call.argument<String>("path")!!,
                    call.argument<Boolean>("dir")!!,
                    result,
                )
                "shareDocument" -> shareDocument(
                    call.argument<String>("tree")!!,
                    call.argument<String>("path")!!,
                    result,
                )
                "thumbnail" -> {
                    val uri = SafBridge.uriOf(call.argument<String>("tree")!!, call.argument<String>("path")!!)
                    val video = call.argument<Boolean>("video")!!
                    val px = call.argument<Int>("px")!!
                    Thumbs.threads.execute {
                        val bytes = Thumbs.of(applicationContext, uri, video, px)
                        runOnUiThread { result.success(bytes) }
                    }
                }
                "openLink" -> openLink(call.argument<String>("url")!!, result)
                "notify" -> {
                    Notices.show(
                        this,
                        call.argument<String>("tag")!!,
                        call.argument<String>("title")!!,
                        call.argument<String>("text")!!,
                    )
                    result.success(null)
                }
                "notificationsAllowed" -> result.success(Notices.allowed(this))
                "askNotifications" -> askNotifications(result)
                "openNotificationSettings" -> {
                    openNotificationSettings()
                    result.success(null)
                }
                "saveText" -> saveText(
                    call.argument<String>("name")!!,
                    call.argument<String>("text")!!,
                    result,
                )
                else -> result.notImplemented()
            }
        }
    }

    /** singleTop: a share while Syncmax is open arrives here. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (keepShare(intent)) channel?.invokeMethod("shared", null)
    }

    /** Keep the files of a share intent; true if it had any. Text shared
     *  on its own is left for quick send (0.4). */
    private fun keepShare(intent: Intent?): Boolean {
        val uris = when (intent?.action) {
            Intent.ACTION_SEND -> listOfNotNull(streamOf(intent))
            Intent.ACTION_SEND_MULTIPLE -> streamsOf(intent)
            else -> emptyList()
        }
        if (uris.isEmpty()) return false
        shared = uris
        return true
    }

    @Suppress("DEPRECATION")
    private fun streamOf(intent: Intent): Uri? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            intent.getParcelableExtra(Intent.EXTRA_STREAM)
        }

    @Suppress("DEPRECATION")
    private fun streamsOf(intent: Intent): List<Uri> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)
        }.orEmpty()

    override fun onDestroy() {
        conditions?.close()
        conditions = null
        super.onDestroy()
    }

    /**
     * Hand a document of a synced tree to another app (D24): a file to the
     * app that opens its type, a directory to the Files app. Android has no
     * way to show a file selected in its folder, so "Show in folder" opens
     * the folder (A: DocumentsUI answers VIEW of a directory; not yet
     * checked on a device).
     */
    private fun openDocument(tree: String, path: String, dir: Boolean, result: MethodChannel.Result) {
        val uri = SafBridge.uriOf(tree, path)
        val type = if (dir) DocumentsContract.Document.MIME_TYPE_DIR else contentResolver.getType(uri)
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, type ?: "application/octet-stream")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            startActivity(view)
            result.success(null)
        } catch (e: ActivityNotFoundException) {
            val what = if (dir) "folders" else "this kind of file"
            result.error("no-app", "No app on this phone opens $what.", null)
        } catch (e: SecurityException) {
            result.error("denied", "Android refused to open it: ${e.message}", null)
        }
    }

    /** Android's share sheet for one file (D40). */
    private fun shareDocument(tree: String, path: String, result: MethodChannel.Result) {
        val uri = SafBridge.uriOf(tree, path)
        val send = Intent(Intent.ACTION_SEND)
            .setType(contentResolver.getType(uri) ?: "application/octet-stream")
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        // The sheet and the chosen app get their read access from this.
        send.clipData = ClipData.newRawUri(null, uri)
        val sheet = Intent.createChooser(send, null)
        // Syncmax takes shares too (D35), but this file is already here.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            sheet.putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, arrayOf(componentName))
        }
        startActivity(sheet)
        result.success(null)
    }

    private fun openLink(url: String, result: MethodChannel.Result) {
        try {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
            result.success(null)
        } catch (e: ActivityNotFoundException) {
            result.error("no-app", "No app on this phone opens web pages.", null)
        }
    }

    /** Android 13 and later show a dialog, at most twice ever; before that
     *  notifications are on unless the user turned them off. */
    private fun askNotifications(result: MethodChannel.Result) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || Notices.allowed(this)) {
            result.success(Notices.allowed(this))
            return
        }
        if (pendingAsk != null) {
            result.error("busy", "Android is already asking", null)
            return
        }
        pendingAsk = result
        requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), ASK_REQUEST)
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<String>,
        grantResults: IntArray,
    ) {
        if (requestCode == ASK_REQUEST) {
            pendingAsk?.success(Notices.allowed(this))
            pendingAsk = null
        } else if (requestCode == CAMERA_ASK_REQUEST) {
            cameraAnswered(grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED)
        } else {
            super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        }
    }

    private fun openNotificationSettings() {
        val page = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
        } else {
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName"))
        }
        startActivity(page)
    }

    /** Let the user choose where a text file goes; answers false if they
     *  cancelled. */
    private fun saveText(name: String, text: String, result: MethodChannel.Result) {
        if (pendingSave != null) {
            result.error("busy", "a file picker is already open", null)
            return
        }
        pendingSave = result to text
        val pick = Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_TITLE, name)
        @Suppress("DEPRECATION")
        startActivityForResult(pick, SAVE_REQUEST)
    }

    private fun finishSave(resultCode: Int, uri: Uri?) {
        val (result, text) = pendingSave ?: return
        pendingSave = null
        if (resultCode != RESULT_OK || uri == null) {
            result.success(false)
            return
        }
        try {
            val out = contentResolver.openOutputStream(uri, "wt")
                ?: throw FileNotFoundException(uri.toString())
            out.use { it.write(text.toByteArray()) }
            result.success(true)
        } catch (e: Exception) {
            Log.w(TAG, "could not save a text file", e)
            result.error("unwritable", "Android could not save the file: ${e.message}", null)
        }
    }

    private fun deviceName(): String =
        Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME)
            ?: "${Build.MANUFACTURER} ${Build.MODEL}"

    /**
     * Where the folder picker opens (D26): Documents/Syncmax, made first.
     * Android 11 and later let any app make a folder under Documents
     * without a storage permission; Android 10 and older do not, and there
     * the picker opens at Documents, where its "new folder" button can
     * make Syncmax.
     */
    @Suppress("DEPRECATION")
    private fun pickerStart(): String {
        val docs = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS)
        val dir = File(docs, DEFAULT_DIR)
        val made = dir.isDirectory ||
            (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && dir.mkdirs())
        if (!made) Log.i(TAG, "could not make ${dir.path}; the picker opens at Documents")
        return if (made) "primary:Documents/$DEFAULT_DIR" else "primary:Documents"
    }

    /** The system folder picker; `start` is a document id such as
     *  "primary:Documents". */
    @Suppress("DEPRECATION")
    private fun pickTree(request: Int, start: String?) {
        val pick = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        if (start != null) {
            pick.putExtra(
                DocumentsContract.EXTRA_INITIAL_URI,
                DocumentsContract.buildDocumentUri(SafBridge.PROVIDER, start),
            )
        }
        startActivityForResult(pick, request)
    }

    @Deprecated("FlutterActivity still routes results through this")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        when (requestCode) {
            PICK_REQUEST -> finishPick(resultCode, data?.data)
            FILES_REQUEST -> finishFiles(resultCode, data)
            CAMERA_REQUEST -> finishCamera(resultCode)
            SELFTEST_REQUEST -> runSelftest(resultCode, data?.data)
            SAVE_REQUEST -> finishSave(resultCode, data?.data)
            else -> {
                @Suppress("DEPRECATION")
                super.onActivityResult(requestCode, resultCode, data)
            }
        }
    }

    /** Keep the folder's permission across restarts, and refuse providers
     *  Syncmax does not support (M4 plan). */
    private fun finishPick(resultCode: Int, tree: Uri?) {
        val result = pendingPick ?: return
        pendingPick = null
        when {
            resultCode != RESULT_OK || tree == null -> result.success(null)
            !SafBridge.supported(tree.toString()) -> result.error(
                "unsupported",
                "Pick a folder on this phone's own storage. Folders on SD cards " +
                    "and in cloud apps cannot sync yet.",
                null,
            )
            else -> {
                keep(tree)
                result.success(tree.toString())
            }
        }
    }

    /** Pick files to add, by the names of `PickFrom` in host.dart (D34,
     *  D41). */
    private fun pickFiles(from: String) {
        // The QR scanner puts the camera permission in the manifest. Android
        // then opens no camera app for Syncmax until the user grants it.
        if (from == "camera" &&
            checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), CAMERA_ASK_REQUEST)
            return
        }
        val pick = when (from) {
            "photos" -> albums("image/*", "images_root")
            "videos" -> albums("video/*", "videos_root")
            "camera" -> camera()
            else -> documentPicker("*/*")
        }
        try {
            @Suppress("DEPRECATION")
            startActivityForResult(pick, if (from == "camera") CAMERA_REQUEST else FILES_REQUEST)
        } catch (e: ActivityNotFoundException) {
            Log.w(TAG, "no app for ${pick.action} ($from)", e)
            photo = null
            failPick("none", "No app on this phone can do that.")
        }
    }

    private fun failPick(code: String, message: String) {
        val result = pendingFiles
        pendingFiles = null
        result?.error(code, message, null)
    }

    /** After the camera question. Android asks at most twice, then answers
     *  no by itself, so the message says where to change it. */
    private fun cameraAnswered(allowed: Boolean) {
        when {
            // Syncmax was closed meanwhile; nobody waits for a photo.
            pendingFiles == null -> Unit
            allowed -> pickFiles("camera")
            else -> failPick(
                "denied",
                "Syncmax may not use the camera. You can allow it in the phone's " +
                    "settings, under Apps, Syncmax, Permissions.",
            )
        }
    }

    /** The system file picker, several files at once. */
    private fun documentPicker(type: String): Intent =
        Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(type)
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)

    /**
     * The file picker on its list of albums. Android's photo picker renames
     * photos and cuts their location out, and Google Photos cannot hand back
     * a single one (D41). Without a start page the picker opens the folder
     * used last.
     */
    private fun albums(type: String, root: String): Intent =
        documentPicker(type).putExtra(
            DocumentsContract.EXTRA_INITIAL_URI,
            DocumentsContract.buildRootUri("com.android.providers.media.documents", root),
        )

    /** The camera app, writing into a file of ours. */
    private fun camera(): Intent {
        val name = "IMG_" + SimpleDateFormat("yyyyMMdd_HHmmss", Locale.ROOT).format(Date()) + ".jpg"
        val dir = File(cacheDir, "camera").apply { mkdirs() }
        val uri = FileProvider.getUriForFile(this, photoAuthority(), File(dir, name))
        photo = uri
        return Intent(MediaStore.ACTION_IMAGE_CAPTURE).putExtra(MediaStore.EXTRA_OUTPUT, uri)
    }

    private fun photoAuthority() = "$packageName.camera"

    private fun finishFiles(resultCode: Int, data: Intent?) {
        val uris = data?.clipData?.let { clip -> (0 until clip.itemCount).map { clip.getItemAt(it).uri } }
            ?: listOfNotNull(data?.data)
        picked(if (resultCode == RESULT_OK) uris else emptyList())
    }

    private fun finishCamera(resultCode: Int) {
        val uri = photo ?: return
        photo = null
        if (resultCode != RESULT_OK) forgetPhotos(listOf(uri))
        picked(if (resultCode == RESULT_OK) listOf(uri) else emptyList())
    }

    /** Hand picked files to the waiting Dart call. Android can close
     *  Syncmax while a picker or the camera is open; no call waits then,
     *  and the files take the way of a share: the user picks a folder. */
    private fun picked(uris: List<Uri>) {
        val result = pendingFiles
        pendingFiles = null
        if (result != null) {
            openAll(uris, result)
        } else if (uris.isNotEmpty()) {
            shared = uris
            channel?.invokeMethod("shared", null)
        }
    }

    /** Delete our own copies of camera photos among `uris`. What is open
     *  already stays readable. */
    private fun forgetPhotos(uris: List<Uri>) {
        for (uri in uris) {
            if (uri.authority == photoAuthority()) contentResolver.delete(uri, null, null)
        }
    }

    /** Answer Dart with each file's name and a detached read-only file
     *  descriptor, which the Rust side then owns and closes. */
    private fun openAll(uris: List<Uri>, result: MethodChannel.Result) {
        val picked = mutableListOf<Map<String, Any>>()
        try {
            for (uri in uris) {
                picked.add(mapOf("name" to displayName(uri), "fd" to openDetached(uri)))
            }
        } catch (e: Exception) {
            // Close what was opened: Dart never sees these.
            for (p in picked) closeFd(p["fd"] as Int)
            Log.w(TAG, "could not open a picked file", e)
            result.error("unreadable", "Android could not open a file: ${e.message}", null)
            return
        }
        forgetPhotos(uris)
        result.success(picked)
    }

    /** The name the sending app gives the file; the URI's last part if it
     *  gives none or refuses the query. */
    private fun displayName(uri: Uri): String {
        try {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) return c.getString(0)
            }
        } catch (e: RuntimeException) {
            Log.w(TAG, "no display name for $uri", e)
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "file"
    }

    private fun openDetached(uri: Uri): Int =
        (contentResolver.openFileDescriptor(uri, "r") ?: throw FileNotFoundException(uri.toString()))
            .detachFd()

    private fun closeFd(fd: Int) {
        android.os.ParcelFileDescriptor.adoptFd(fd).close()
    }

    private fun keep(tree: Uri) {
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        contentResolver.takePersistableUriPermission(tree, flags)
    }

    /**
     * Debug builds only: run the Fs conformance suite on a picked folder
     * through SAF. Start with
     * `adb shell am start -n dev.syncmax.syncmax/.MainActivity --ez syncmax.selftest true
     *  --es syncmax.selftest.start primary:SyncmaxTest`; the result goes to
     * logcat under the tag "syncmax".
     */
    private fun runSelftest(resultCode: Int, tree: Uri?) {
        if (resultCode != RESULT_OK || tree == null) {
            Log.w(TAG, "selftest: no folder picked")
            return
        }
        keep(tree)
        Thread {
            // Rust logs the report too; this line says the call returned.
            Log.i(TAG, "selftest returned: " + Native.selftest(tree.toString()))
        }.start()
    }

    companion object {
        const val TAG = "syncmax"
        /** The folder under Documents that holds Syncmax's folders (D26). */
        const val DEFAULT_DIR = "Syncmax"
        const val CHANNEL = "dev.syncmax/host"
        const val SELFTEST_EXTRA = "syncmax.selftest"
        const val SELFTEST_START = "syncmax.selftest.start"
        const val PICK_REQUEST = 7300
        const val SELFTEST_REQUEST = 7301
        const val FILES_REQUEST = 7302
        const val SAVE_REQUEST = 7303
        const val ASK_REQUEST = 7304
        const val CAMERA_REQUEST = 7305
        const val CAMERA_ASK_REQUEST = 7306
        const val PHOTO_STATE = "syncmax.photo"
    }
}
