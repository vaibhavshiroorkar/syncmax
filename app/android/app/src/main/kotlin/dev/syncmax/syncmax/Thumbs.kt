package dev.syncmax.syncmax

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.graphics.Point
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import android.util.Log
import androidx.annotation.RequiresApi
import java.io.ByteArrayOutputStream
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/** Thumbnails for the Files page (D39), made by Android and kept nowhere:
 *  the page holds the ones it shows. */
object Thumbs {
    private const val SMALL = 160

    /** Not the main thread: a photo without a small copy inside is read
     *  whole. */
    val threads: ExecutorService = Executors.newFixedThreadPool(3)

    /** A JPEG or PNG at most about `px` wide and high, or null if Android
     *  can make none. */
    fun of(context: Context, uri: Uri, video: Boolean, px: Int): ByteArray? {
        val bitmap = try {
            if (video) frame(context, uri, px)
            else if (px > SMALL && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) photo(context, uri, px)
            else DocumentsContract.getDocumentThumbnail(context.contentResolver, uri, Point(px, px), null)
        } catch (e: Exception) {
            // A damaged file, or one that just went away: it keeps its icon.
            Log.i(MainActivity.TAG, "no thumbnail for $uri: $e")
            null
        } ?: return null
        val out = ByteArrayOutputStream()
        val format = if (bitmap.hasAlpha()) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG
        bitmap.compress(format, 85, out)
        bitmap.recycle()
        return out.toByteArray()
    }

    /** The storage provider answers with the small copy inside a photo,
     *  often 160 pixels wide: too blurred for a tile. */
    @RequiresApi(Build.VERSION_CODES.P)
    private fun photo(context: Context, uri: Uri, px: Int): Bitmap =
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { d, info, _ ->
            val scale = px.toFloat() / maxOf(info.size.width, info.size.height)
            if (scale < 1) {
                d.setTargetSize(
                    maxOf(1, (info.size.width * scale).toInt()),
                    maxOf(1, (info.size.height * scale).toInt()),
                )
            }
            // One that compress() can read.
            d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        }

    /** The storage provider has thumbnails for pictures only. */
    private fun frame(context: Context, uri: Uri, px: Int): Bitmap? {
        val reader = MediaMetadataRetriever()
        try {
            reader.setDataSource(context, uri)
            val sync = MediaMetadataRetriever.OPTION_CLOSEST_SYNC
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
                return reader.getScaledFrameAtTime(-1, sync, px, px)
            }
            val whole = reader.getFrameAtTime(-1, sync) ?: return null
            val scale = px.toFloat() / maxOf(whole.width, whole.height)
            if (scale >= 1) return whole
            val small = Bitmap.createScaledBitmap(
                whole,
                maxOf(1, (whole.width * scale).toInt()),
                maxOf(1, (whole.height * scale).toInt()),
                true,
            )
            whole.recycle()
            return small
        } finally {
            reader.release()
        }
    }
}
