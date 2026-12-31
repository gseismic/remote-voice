package com.remotevoice.app

import com.google.zxing.BinaryBitmap
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader

/** 相机线程独占本帧的亮度副本。定位失败时倒转扫描方向，最多重试一次。 */
internal fun decodePairingQr(reader: QRCodeReader, frame: PlanarYUVLuminanceSource): String? {
    fun read(source: PlanarYUVLuminanceSource): String? = try {
        reader.decode(BinaryBitmap(HybridBinarizer(source))).text
    } catch (_: ReaderException) {
        null
    }

    read(frame)?.let { return it }
    val pixels = frame.matrix
    pixels.reverse()
    val w = frame.width
    val h = frame.height
    return read(PlanarYUVLuminanceSource(pixels, w, h, 0, 0, w, h, false))
}
