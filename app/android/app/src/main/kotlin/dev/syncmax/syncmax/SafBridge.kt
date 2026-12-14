package dev.syncmax.syncmax

import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.FileNotFoundException
import java.util.UUID

/**
 * The Storage Access Framework calls behind the Rust `SafFs` (D17). Rust
 * calls these static methods over JNI; paths are folder-relative with "/".
 *
 * Only the phone's own storage provider is supported (M4 plan): its
 * document ids are "<root id>/<path>", so a path maps to an id without a
 * query per folder level (A, AOSP ExternalStorageProvider).
 *
 * SAF has no rename that refuses to replace. [rename] checks first, moves
 * with moveDocument (which this provider refuses onto an existing name,
 * A), and renames inside the target folder, where the provider picks a
 * new name instead of replacing; a changed name is undone and reported as
 * "exists". A user file never passes through `.syncmax/tmp`, which is
 * wiped at start.
 */
object SafBridge {
    const val PROVIDER = "com.android.externalstorage.documents"
    private const val OCTET = "application/octet-stream"
    const val OK = 0
    const val EXISTS = 1
    const val MISSING = 2

    @Volatile private var context: Context? = null

    fun init(ctx: Context) {
        context = ctx.applicationContext
    }

    private val resolver get() = (context ?: error("SafBridge.init was not called")).contentResolver

    private fun tree(t: String): Uri = Uri.parse(t)

    private fun idOf(t: String, path: String): String {
        val root = DocumentsContract.getTreeDocumentId(tree(t))
        if (path.isEmpty()) return root
        return if (root.endsWith(":")) root + path else "$root/$path"
    }

    private fun uriOf(t: String, path: String): Uri =
        DocumentsContract.buildDocumentUriUsingTree(tree(t), idOf(t, path))

    private fun parent(path: String) = path.substringBeforeLast('/', "")
    private fun name(path: String) = path.substringAfterLast('/')
    private fun join(dir: String, name: String) = if (dir.isEmpty()) name else "$dir/$name"

    /** True if this tree is on a provider Syncmax supports. */
    @JvmStatic
    fun supported(t: String): Boolean = tree(t).authority == PROVIDER

    /** "size\tmtimeMillis\tisDir", or null if nothing is at `path`. */
    @JvmStatic
    fun stat(t: String, path: String): String? {
        val cols = arrayOf(Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_MIME_TYPE)
        return try {
            resolver.query(uriOf(t, path), cols, null, null, null)?.use { c ->
                if (!c.moveToFirst()) null
                else "${c.getLong(0)}\t${c.getLong(1)}\t${c.getString(2) == Document.MIME_TYPE_DIR}"
            }
        } catch (e: FileNotFoundException) {
            null
        } catch (e: IllegalArgumentException) {
            // The provider's answer for a document id with no file behind it.
            null
        }
    }

    private fun exists(t: String, path: String) = stat(t, path) != null

    /** Every regular file under the root, `.syncmax` skipped:
     *  lines of "path\tsize\tmtimeMillis". */
    @JvmStatic
    fun walk(t: String): String {
        val out = StringBuilder()
        walkDir(t, "", out)
        return out.toString()
    }

    private fun walkDir(t: String, dir: String, out: StringBuilder) {
        val kids = DocumentsContract.buildChildDocumentsUriUsingTree(tree(t), idOf(t, dir))
        val cols = arrayOf(
            Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED,
        )
        val dirs = ArrayList<String>()
        resolver.query(kids, cols, null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val path = join(dir, c.getString(0))
                if (path == ".syncmax") continue
                if (c.getString(1) == Document.MIME_TYPE_DIR) dirs.add(path)
                else out.append(path).append('\t').append(c.getLong(2)).append('\t')
                    .append(c.getLong(3)).append('\n')
            }
        } ?: throw FileNotFoundException("cannot list $dir")
        for (d in dirs) walkDir(t, d, out)
    }

    /** Create every missing folder of `dir`. */
    @JvmStatic
    fun mkdirs(t: String, dir: String) {
        if (dir.isEmpty() || exists(t, dir)) return
        mkdirs(t, parent(dir))
        val made = DocumentsContract.createDocument(resolver, uriOf(t, parent(dir)), Document.MIME_TYPE_DIR, name(dir))
            ?: throw FileNotFoundException("cannot create folder $dir")
        if (DocumentsContract.getDocumentId(made) != idOf(t, dir)) {
            DocumentsContract.deleteDocument(resolver, made)
            throw IllegalStateException("the provider renamed new folder $dir")
        }
    }

    /** Open a file; returns a detached fd the caller owns, or -1 if the
     *  file is missing and `create` is false. Modes as ParcelFileDescriptor. */
    @JvmStatic
    fun open(t: String, path: String, mode: String, create: Boolean): Int {
        if (!exists(t, path)) {
            if (!create) return -1
            createEmpty(t, path)
        }
        val pfd: ParcelFileDescriptor = resolver.openFileDescriptor(uriOf(t, path), mode)
            ?: throw FileNotFoundException("cannot open $path")
        return pfd.detachFd()
    }

    /** Create a new empty file; fails if anything is at `path`. */
    @JvmStatic
    fun createEmpty(t: String, path: String) {
        if (exists(t, path)) throw IllegalStateException("$path exists")
        mkdirs(t, parent(path))
        val made = DocumentsContract.createDocument(resolver, uriOf(t, parent(path)), OCTET, name(path))
            ?: throw FileNotFoundException("cannot create $path")
        if (DocumentsContract.getDocumentId(made) != idOf(t, path)) {
            // An extension or " (1)" was added: not the name asked for.
            DocumentsContract.deleteDocument(resolver, made)
            throw IllegalStateException("the provider renamed new file $path")
        }
    }

    /** Delete a file or a whole folder. False if nothing was there. */
    @JvmStatic
    fun delete(t: String, path: String): Boolean {
        if (!exists(t, path)) return false
        return DocumentsContract.deleteDocument(resolver, uriOf(t, path))
    }

    /** Delete `dir` if it is an empty folder. */
    @JvmStatic
    fun deleteIfEmpty(t: String, dir: String): Boolean {
        val kids = DocumentsContract.buildChildDocumentsUriUsingTree(tree(t), idOf(t, dir))
        val empty = try {
            resolver.query(kids, arrayOf(Document.COLUMN_DOCUMENT_ID), null, null, null)
                ?.use { it.count == 0 } ?: false
        } catch (e: FileNotFoundException) {
            false
        }
        return empty && DocumentsContract.deleteDocument(resolver, uriOf(t, dir))
    }

    /** Move `from` to `to` without replacing anything: OK, EXISTS or MISSING. */
    @JvmStatic
    fun rename(t: String, from: String, to: String): Int {
        if (!exists(t, from)) return MISSING
        if (exists(t, to)) return EXISTS
        mkdirs(t, parent(to))
        val (fromDir, fromName) = parent(from) to name(from)
        val (toDir, toName) = parent(to) to name(to)
        return when {
            fromDir == toDir -> renameIn(t, from, toName)
            fromName == toName -> move(t, from, toDir)
            // An engine temp file sits alone in its own folder, so it can
            // take its final name there without meeting another file.
            from.startsWith(".syncmax/tmp/") -> {
                val r = renameIn(t, from, toName)
                if (r != OK) return r
                val staged = join(fromDir, toName)
                val m = move(t, staged, toDir)
                if (m != OK) renameIn(t, staged, fromName)
                m
            }
            else -> moveThenRename(t, from, toDir, toName)
        }
    }

    /** A user file to another folder and name. Moving first keeps it out of
     *  `.syncmax/tmp`; if the target folder already has its name, it goes
     *  through a staging folder that start-up never wipes. */
    private fun moveThenRename(t: String, from: String, toDir: String, toName: String): Int {
        val fromName = name(from)
        if (exists(t, join(toDir, fromName))) {
            val stage = ".syncmax/stage/" + UUID.randomUUID()
            mkdirs(t, stage)
            val r = moveThenRename(t, from, stage, toName)
            if (r != OK) return r
            val m = move(t, join(stage, toName), toDir)
            if (m == OK) DocumentsContract.deleteDocument(resolver, uriOf(t, stage))
            return m
        }
        val m = move(t, from, toDir)
        if (m != OK) return m
        val moved = join(toDir, fromName)
        val r = renameIn(t, moved, toName)
        if (r != OK) {
            // Put it back where it was.
            move(t, moved, parent(from))
        }
        return r
    }

    private fun renameIn(t: String, path: String, newName: String): Int {
        val dir = parent(path)
        if (exists(t, join(dir, newName))) return EXISTS
        val renamed = DocumentsContract.renameDocument(resolver, uriOf(t, path), newName)
        val nowId = renamed?.let { DocumentsContract.getDocumentId(it) } ?: idOf(t, path)
        if (nowId != idOf(t, join(dir, newName))) {
            // The provider changed the name (a file appeared meanwhile):
            // undo, and report that the name is taken.
            if (renamed != null) DocumentsContract.renameDocument(resolver, renamed, name(path))
            return EXISTS
        }
        return OK
    }

    private fun move(t: String, path: String, toDir: String): Int {
        if (exists(t, join(toDir, name(path)))) return EXISTS
        return try {
            DocumentsContract.moveDocument(resolver, uriOf(t, path), uriOf(t, parent(path)), uriOf(t, toDir))
                ?: throw IllegalStateException("move of $path returned nothing")
            OK
        } catch (e: IllegalStateException) {
            // The provider refuses a move onto an existing name.
            if (exists(t, join(toDir, name(path)))) EXISTS else throw e
        }
    }

    /** A unique folder name for one temp file. */
    @JvmStatic
    fun newTempDir(): String = ".syncmax/tmp/" + UUID.randomUUID().toString()
}
