package dev.syncmax.syncmax

import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.FileNotFoundException
import java.io.IOException

/**
 * Single Storage Access Framework calls, for the Rust `SafOps` in
 * `app/rust/src/android/` (M4 plan, choice 5). Each method does one
 * provider call and reports what happened; the rules that keep files safe
 * (never replace, undo a changed name, stage and put back) are in Rust,
 * `crates/fs/src/saf/`, where they are tested.
 *
 * Paths are folder-relative with "/", "" being the tree's root. Only the
 * phone's own storage provider is supported: its document ids are
 * "<root id>/<path>", so a path maps to an id with no query (A, AOSP
 * ExternalStorageProvider; the conformance suite checks it on a device).
 *
 * Failures throw: FileNotFoundException for a missing document,
 * IOException otherwise. Rust turns them into io errors.
 */
object SafBridge {
    const val PROVIDER = "com.android.externalstorage.documents"
    private const val OCTET = "application/octet-stream"
    const val OK = 0
    const val EXISTS = 1

    @Volatile private var context: Context? = null

    @JvmStatic
    fun init(ctx: Context) {
        context = ctx.applicationContext
    }

    private val resolver
        get() = (context ?: throw IllegalStateException("SafBridge.init was not called")).contentResolver

    private fun rootId(t: String) = DocumentsContract.getTreeDocumentId(Uri.parse(t))

    private fun idOf(t: String, path: String): String {
        val root = rootId(t)
        if (path.isEmpty()) return root
        return if (root.endsWith(":")) root + path else "$root/$path"
    }

    /** The folder-relative path of a document id from this tree. */
    private fun pathOf(t: String, id: String): String {
        val root = rootId(t)
        if (id == root) return ""
        val prefix = if (root.endsWith(":")) root else "$root/"
        if (!id.startsWith(prefix)) throw IOException("document $id is outside the tree $root")
        return id.substring(prefix.length)
    }

    private fun uriOf(t: String, path: String): Uri =
        DocumentsContract.buildDocumentUriUsingTree(Uri.parse(t), idOf(t, path))

    private fun parent(path: String) = path.substringBeforeLast('/', "")
    private fun join(dir: String, name: String) = if (dir.isEmpty()) name else "$dir/$name"

    /** True if this tree is on a provider Syncmax supports. */
    @JvmStatic
    fun supported(t: String): Boolean = Uri.parse(t).authority == PROVIDER

    /** [isDir (0 or 1), size, mtime in ms], or null if nothing is there. */
    @JvmStatic
    fun stat(t: String, path: String): LongArray? {
        val cols = arrayOf(Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED)
        return try {
            resolver.query(uriOf(t, path), cols, null, null, null)?.use { c ->
                if (!c.moveToFirst()) null
                else longArrayOf(if (c.getString(0) == Document.MIME_TYPE_DIR) 1 else 0, c.getLong(1), c.getLong(2))
            }
        } catch (e: FileNotFoundException) {
            null
        } catch (e: IllegalArgumentException) {
            // The provider's answer for an id with no file behind it.
            null
        }
    }

    /** The children of `dir`: names, and per child [isDir, size, mtime] in
     *  `meta` order. Null if `dir` is not a folder. */
    @JvmStatic
    fun list(t: String, dir: String): Array<Any>? {
        val kids = DocumentsContract.buildChildDocumentsUriUsingTree(Uri.parse(t), idOf(t, dir))
        val cols = arrayOf(
            Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED,
        )
        val names = ArrayList<String>()
        val meta = ArrayList<Long>()
        try {
            resolver.query(kids, cols, null, null, null)?.use { c ->
                while (c.moveToNext()) {
                    names.add(c.getString(0))
                    meta.add(if (c.getString(1) == Document.MIME_TYPE_DIR) 1 else 0)
                    meta.add(c.getLong(2))
                    meta.add(c.getLong(3))
                }
            } ?: return null
        } catch (e: FileNotFoundException) {
            return null
        } catch (e: IllegalArgumentException) {
            return null
        }
        return arrayOf(names.toTypedArray(), meta.toLongArray())
    }

    /** Make an empty file or folder; returns the path the provider gave it. */
    @JvmStatic
    fun create(t: String, dir: String, name: String, folder: Boolean): String {
        val mime = if (folder) Document.MIME_TYPE_DIR else OCTET
        val made = DocumentsContract.createDocument(resolver, uriOf(t, dir), mime, name)
            ?: throw IOException("the provider did not create ${join(dir, name)}")
        return pathOf(t, DocumentsContract.getDocumentId(made))
    }

    /** Rename in place; returns the path the provider gave it. */
    @JvmStatic
    fun rename(t: String, path: String, name: String): String {
        // Null means failure here: Rust never renames to the same name.
        val renamed = DocumentsContract.renameDocument(resolver, uriOf(t, path), name)
            ?: throw IOException("the provider did not rename $path to $name")
        return pathOf(t, DocumentsContract.getDocumentId(renamed))
    }

    /** Move into `toDir`, keeping the name: OK, or EXISTS if it is taken. */
    @JvmStatic
    fun move(t: String, path: String, toDir: String): Int {
        val name = path.substringAfterLast('/')
        val moved = DocumentsContract.moveDocument(resolver, uriOf(t, path), uriOf(t, parent(path)), uriOf(t, toDir))
        if (moved != null) return OK
        // The provider refuses a move onto a taken name, and DocumentsContract
        // turns that into null.
        if (stat(t, join(toDir, name)) != null) return EXISTS
        throw IOException("the provider did not move $path to $toDir")
    }

    /** Delete a file, or a folder with everything in it. */
    @JvmStatic
    fun delete(t: String, path: String) {
        if (!DocumentsContract.deleteDocument(resolver, uriOf(t, path))) {
            throw IOException("the provider did not delete $path")
        }
    }

    /** A file descriptor the caller owns, mode as ParcelFileDescriptor ("r",
     *  "rw"); -1 if the file is missing. */
    @JvmStatic
    fun open(t: String, path: String, mode: String): Int {
        val pfd: ParcelFileDescriptor = try {
            resolver.openFileDescriptor(uriOf(t, path), mode)
        } catch (e: FileNotFoundException) {
            return -1
        } ?: return -1
        return pfd.detachFd()
    }
}
