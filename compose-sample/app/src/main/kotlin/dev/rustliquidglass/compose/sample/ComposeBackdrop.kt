package dev.rustliquidglass.compose.sample

import android.graphics.Bitmap
import androidx.compose.foundation.ScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.unit.IntSize
import dev.rustliquidglass.host.LiquidGlassView
import java.nio.Buffer
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay

@Composable
internal fun ComposeBackdrop(
    glass: LiquidGlassView?,
    viewport: IntSize,
    scroll: ScrollState,
    content: @Composable (Modifier) -> Unit,
) {
    val pageLayer = rememberGraphicsLayer()
    val cropLayer = rememberGraphicsLayer()
    val draws = remember { Channel<Unit>(Channel.CONFLATED) }
    val rgba = remember { RgbaBuffer() }

    LaunchedEffect(glass, viewport) {
        if (glass == null || viewport.width <= 0 || viewport.height <= 0) return@LaunchedEffect
        for (draw in draws) {
            if (cropLayer.size == IntSize.Zero) continue
            val image = cropLayer.toImageBitmap().asAndroidBitmap()
            try {
                if (glass.isAttachedToWindow && glass.width == viewport.width && glass.height == viewport.height) {
                    glass.submitBackdropRgba(image.width, image.height, rgba.pack(image))
                }
            } finally {
                image.recycle()
            }
            // Keep only the newest drawing while bitmap readback is rate limited.
            delay(32)
        }
    }

    content(Modifier.drawWithContent {
        // Observe the scroll position in this draw scope. Child placement can change
        // during scrolling without the parent recomposing.
        scroll.value
        pageLayer.record { this@drawWithContent.drawContent() }
        drawLayer(pageLayer)

        if (viewport.width <= 0 || viewport.height <= 0 ||
            viewport.width > pageLayer.size.width || viewport.height > pageLayer.size.height
        ) return@drawWithContent

        val crop = IntSize((viewport.width + 1) / 2, (viewport.height + 1) / 2)
        val top = (pageLayer.size.height - viewport.height).toFloat()
        cropLayer.record(size = crop) {
            clipRect {
                scale(crop.width.toFloat() / viewport.width, crop.height.toFloat() / viewport.height,
                    pivot = Offset.Zero) {
                    translate(top = -top) { drawLayer(pageLayer) }
                }
            }
        }
        draws.trySend(Unit)
    })
}

private class RgbaBuffer {
    private var argb = IntArray(0)
    private var bytes = ByteBuffer.allocateDirect(0).order(ByteOrder.BIG_ENDIAN)

    fun pack(bitmap: Bitmap): ByteBuffer {
        val count = bitmap.width * bitmap.height
        if (argb.size != count) {
            argb = IntArray(count)
            bytes = ByteBuffer.allocateDirect(count * Int.SIZE_BYTES).order(ByteOrder.BIG_ENDIAN)
        }

        val readable = if (bitmap.config == Bitmap.Config.HARDWARE) {
            checkNotNull(bitmap.copy(Bitmap.Config.ARGB_8888, false))
        } else {
            bitmap
        }
        try {
            readable.getPixels(argb, 0, readable.width, 0, 0, readable.width, readable.height)
        } finally {
            if (readable !== bitmap) readable.recycle()
        }

        (bytes as Buffer).clear()
        val rgba = bytes.asIntBuffer()
        // getPixels returns top-down ARGB ints. The page background fills every pixel.
        for (pixel in argb) rgba.put((pixel shl 8) or 0xff)
        return bytes
    }
}
