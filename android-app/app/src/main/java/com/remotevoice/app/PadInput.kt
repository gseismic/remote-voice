package com.remotevoice.app

import kotlin.math.hypot

/** 一次触摸序列使用 dp 坐标，时间使用 MotionEvent 的单调毫秒时间。 */
internal class PadInput(private val emit: (MouseReport) -> Unit) {
    enum class Action { DOWN, MOVE, SECOND, LIFT, UP, CANCEL }
    data class Point(val x: Float, val y: Float) {
        fun distance(other: Point) = hypot(x - other.x, y - other.y)
    }

    var speed = 2f
    var reverseScroll = false
    private var first: Point? = null
    private var second: Point? = null
    private var last = Point(0f, 0f)
    private var started = 0L
    private var moved = false
    private var drag = false
    private var held = 0
    private var lastTap: Point? = null
    private var lastTapTime = 0L
    private var restX = 0f
    private var restY = 0f
    private val buttons get() = held or (if (drag) LEFT else 0)

    fun touch(
        action: Action, time: Long, a: Point, b: Point? = null,
        leftClick: () -> Unit = { click(LEFT) },
    ) {
        when (action) {
            Action.DOWN -> {
                cancelGesture()
                first = a
                last = a
                started = time
                drag = held == 0 && time - lastTapTime in 0..300 &&
                    (lastTap?.distance(a) ?: Float.MAX_VALUE) <= 32f
                lastTap = null
                if (drag) emit(MouseReport(buttons))
            }
            Action.SECOND -> {
                if (first == null) return
                if (b == null || second != null || drag || moved || held != 0) {
                    cancelGesture()
                    return
                }
                first = a
                second = b
                last = center(a, b)
            }
            Action.MOVE -> move(a, b)
            Action.LIFT, Action.UP -> {
                if (first == null) return
                move(a, b)
                val two = second != null
                if (!moved && !drag && held == 0 && time - started in 0..250) {
                    if (two) click(RIGHT) else {
                        leftClick()
                        lastTap = a
                        lastTapTime = time
                    }
                }
                // 第一根手指离开就结束双指序列，忽略余下手指直到下一次 DOWN。
                cancelGesture()
            }
            Action.CANCEL -> reset()
        }
    }

    private fun center(a: Point, b: Point) = Point((a.x + b.x) / 2, (a.y + b.y) / 2)

    private fun move(a: Point, b: Point?) {
        val origin = first ?: return
        val other = second
        if ((other == null) != (b == null)) return
        if (!moved && origin.distance(a) <= 3f &&
            (other == null || other.distance(b!!) <= 3f)) return
        moved = true
        val now = if (b == null) a else center(a, b)
        val scale = if (b == null) speed else (if (reverseScroll) -1f else 1f) / 16f
        restX += (now.x - last.x) * scale
        restY += (now.y - last.y) * scale
        last = now
        val x = restX.toInt()
        val y = restY.toInt()
        restX -= x
        restY -= y
        if (x == 0 && y == 0) return
        if (b == null) emit(MouseReport(buttons, x, y))
        else emit(MouseReport(buttons, wheel = -y, pan = x))
    }

    fun button(bit: Int, down: Boolean) {
        lastTap = null
        val before = buttons
        held = if (down) held or bit else held and bit.inv()
        if (first != null) moved = true
        if (before != buttons) emit(MouseReport(buttons))
    }

    fun click(bit: Int) {
        if (buttons != 0) return
        emit(MouseReport(bit))
        emit(MouseReport(0))
    }

    private fun cancelGesture() {
        first = null
        second = null
        moved = false
        restX = 0f
        restY = 0f
        if (drag) {
            drag = false
            emit(MouseReport(buttons))
        }
    }

    fun reset() {
        held = 0
        lastTap = null
        val wasDragging = drag
        cancelGesture()
        if (!wasDragging) emit(MouseReport(0))
    }

    companion object {
        const val LEFT = 1
        const val RIGHT = 2
    }
}

/** 相对鼠标。一次较快的滑动可以产生多条报告，各分量总和保持原值。 */
internal data class MouseReport(
    val buttons: Int,
    val x: Int = 0,
    val y: Int = 0,
    val wheel: Int = 0,
    val pan: Int = 0,
) {
    fun send(boot: Boolean, write: (ByteArray) -> Boolean): Boolean {
        val remaining = if (boot) intArrayOf(x, y) else intArrayOf(x, y, wheel, pan)
        do {
            val bytes = ByteArray(remaining.size + 1)
            bytes[0] = buttons.toByte()
            for (i in remaining.indices) {
                val step = remaining[i].coerceIn(-127, 127)
                remaining[i] -= step
                bytes[i + 1] = step.toByte()
            }
            if (!write(bytes)) return false
        } while (remaining.any { it != 0 })
        return true
    }

    companion object {
        // HID Mouse / Pointer，三个按钮加填充，X、Y、Wheel 及 Consumer AC Pan。
        val descriptor = intArrayOf(
            0x05, 1, 0x09, 2, 0xa1, 1, 0x09, 1, 0xa1, 0,
            0x05, 9, 0x19, 1, 0x29, 3, 0x15, 0, 0x25, 1,
            0x95, 3, 0x75, 1, 0x81, 2, 0x95, 1, 0x75, 5, 0x81, 3,
            0x05, 1, 0x09, 0x30, 0x09, 0x31, 0x09, 0x38,
            0x15, 0x81, 0x25, 0x7f, 0x75, 8, 0x95, 3, 0x81, 6,
            0x05, 0x0c, 0x0a, 0x38, 2, 0x95, 1, 0x81, 6,
            0xc0, 0xc0,
        ).map { it.toByte() }.toByteArray()
    }
}
