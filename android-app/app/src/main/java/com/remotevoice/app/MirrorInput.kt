package com.remotevoice.app

import kotlin.math.roundToInt

/** 绘制和触控共用同一矩形。归一化坐标与压缩帧的分辨率无关。 */
internal data class DesktopRect(val left: Float, val top: Float, val width: Float, val height: Float) {
    data class Point(val x: Int, val y: Int)

    fun map(x: Float, y: Float): Point? {
        if (x !in left..(left + width) || y !in top..(top + height)) return null
        fun coordinate(value: Float) = (value * 32767).roundToInt().coerceIn(0, 32767)
        return Point(coordinate((x - left) / width), coordinate((y - top) / height))
    }

    companion object {
        fun fit(w: Int, h: Int, imageWidth: Int, imageHeight: Int): DesktopRect? {
            if (minOf(w, h, imageWidth, imageHeight) <= 0) return null
            val ratio = minOf(w.toFloat() / imageWidth, h.toFloat() / imageHeight)
            val width = imageWidth * ratio
            val height = imageHeight * ratio
            return DesktopRect((w - width) / 2f, (h - height) / 2f, width, height)
        }
    }
}

/** 网络指针协议。扩展帧只在网络通道使用，不发送到蓝牙设备。 */
internal data class PadPacket(
    val op: Int, val x: Int = 0, val y: Int = 0, val wheel: Int = 0, val pan: Int = 0,
) {
    fun bytes(): ByteArray = java.nio.ByteBuffer.allocate(9).put(op.toByte())
        .putShort(x.toShort()).putShort(y.toShort()).putShort(wheel.toShort()).putShort(pan.toShort()).array()

    fun heartbeat() = when (op) {
        in 0..3 -> PadPacket(op)
        END -> PadPacket(0)
        else -> PadPacket(IDLE)
    }

    companion object {
        const val FRAME = 16
        const val END = 17
        const val IDLE = 18
        const val UP = 32
        const val DOWN = 33
        fun relative(report: MouseReport) =
            PadPacket(report.buttons, report.x, report.y, report.wheel, report.pan)
    }
}
