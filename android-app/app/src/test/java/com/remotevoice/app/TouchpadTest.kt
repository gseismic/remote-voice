package com.remotevoice.app

import com.remotevoice.app.PadInput.Action.*
import com.remotevoice.app.PadInput.Point
import org.junit.Assert.*
import org.junit.Test

/** 从触摸输入到发送给主机的完整字节，主机之外不替换手势和报文实现。 */
class TouchpadTest {
    private val packets = mutableListOf<List<Int>>()
    private val hosts = mutableListOf<String>()
    private val link = PointerLink<String> { host, data ->
        hosts.add(host)
        packets.add(data.map { it.toInt() })
        true
    }
    private val pad = PadInput { link.send(it) }
    private val zero = listOf(0, 0, 0, 0, 0)
    private val left = listOf(1, 0, 0, 0, 0)
    private val right = listOf(2, 0, 0, 0, 0)
    private val p = Point(50f, 20f)
    private val q = Point(90f, 20f)

    private fun connect() {
        assertTrue(link.select("A"))
        assertTrue(link.joined("A"))
    }

    /** 轻微抖动仍算点击，连续短按立即两次下压和释放，长按不误击。 */
    @Test fun tapDoubleAndHold() {
        connect()
        pad.touch(DOWN, 10, p)
        pad.touch(UP, 90, Point(52f, 21f))
        pad.touch(DOWN, 200, p)
        pad.touch(UP, 250, p)
        pad.touch(DOWN, 900, q)
        pad.touch(UP, 1400, q)
        assertEquals(listOf(left, zero, left, zero), packets)
    }

    /** 快速移动不截断和回绕，抬起换位不会产生额外位移。 */
    @Test fun fastMovementAndReposition() {
        connect()
        pad.touch(DOWN, 0, p)
        pad.touch(MOVE, 16, Point(200f, 16f))
        pad.touch(UP, 60, Point(200f, 16f))
        pad.touch(DOWN, 120, Point(1f, 1f))
        pad.touch(UP, 180, Point(1f, 7f))
        assertEquals(listOf(
            listOf(0, 127, -8, 0, 0), listOf(0, 127, 0, 0, 0),
            listOf(0, 46, 0, 0, 0), listOf(0, 0, 12, 0, 0),
        ), packets)
    }

    /** 低速微调逐次积累亚像素，避免缓慢移动始终为零。 */
    @Test fun subpixelMotion() {
        connect()
        pad.speed = 0.5f
        pad.touch(DOWN, 0, p)
        for (i in 1..10) pad.touch(MOVE, i * 10L, Point(50f + i, 20f))
        pad.touch(UP, 130, Point(60f, 20f))
        assertEquals(5, packets.sumOf { it[1] })
        assertTrue(packets.all { it[0] == 0 })
    }

    /** 双指先抬起一根只发右击，余下手指移动再抬起不会产生左击或跳动。 */
    @Test fun rightClickConsumesRemainder() {
        connect()
        pad.touch(DOWN, 0, p)
        pad.touch(SECOND, 20, p, q)
        pad.touch(LIFT, 70, p, q)
        pad.touch(MOVE, 80, q)
        pad.touch(UP, 100, q)
        assertEquals(listOf(right, zero), packets)
    }

    /** 双指位移只滚动，两轴都支持反向，抬起没有附带点击。 */
    @Test fun scrollBothDirections() {
        connect()
        for (reverse in listOf(false, true)) {
            pad.reverseScroll = reverse
            pad.touch(DOWN, 0, p)
            pad.touch(SECOND, 20, p, q)
            pad.touch(MOVE, 40, Point(58f, 28f), Point(98f, 28f))
            pad.touch(LIFT, 60, Point(66f, 52f), Point(106f, 52f))
            pad.touch(UP, 80, p)
        }
        assertEquals(listOf(listOf(0, 0, 0, -2, 1), listOf(0, 0, 0, 2, -1)), packets)
    }

    /** 第三指和系统取消都终止本序列，不应解释为双指右击。 */
    @Test fun rejectExtraFingersAndCancel() {
        connect()
        pad.touch(DOWN, 0, p)
        pad.touch(SECOND, 20, p, q)
        pad.touch(SECOND, 30, p, q)
        pad.touch(LIFT, 50, p, q)
        pad.touch(UP, 80, p)
        assertTrue(packets.isEmpty())
        pad.touch(DOWN, 90, p)
        pad.touch(CANCEL, 110, p)
        pad.touch(UP, 130, p)
        assertEquals(listOf(zero), packets)
    }

    /** 双击按住移动持续携带左键，切后台释放且不复用上次双击。 */
    @Test fun dragAndPause() {
        connect()
        pad.touch(DOWN, 0, p)
        pad.touch(UP, 40, p)
        pad.touch(DOWN, 100, p)
        pad.touch(MOVE, 170, q)
        assertEquals(left, link.snapshot("A").map { it.toInt() })
        assertEquals(zero, link.snapshot("B").map { it.toInt() })
        pad.reset()
        pad.touch(UP, 210, q)
        assertEquals(listOf(left, zero, left, listOf(1, 80, 0, 0, 0), zero), packets)
    }

    /** 独立按键支持跨触摸区域拖动和左右键重叠，观察中途释放顺序。 */
    @Test fun physicalButtonsAndDrag() {
        connect()
        pad.button(PadInput.LEFT, true)
        pad.touch(DOWN, 0, p)
        pad.touch(UP, 30, q)
        pad.button(PadInput.RIGHT, true)
        pad.button(PadInput.LEFT, false)
        pad.button(PadInput.RIGHT, false)
        assertEquals(listOf(left, listOf(1, 80, 0, 0, 0), listOf(3, 0, 0, 0, 0), right, zero), packets)
    }

    /** 只有本次明确选中并已连接的设备能收到输入，离开时向原设备释放。 */
    @Test fun confirmIncomingAndIsolateTargets() {
        assertTrue(link.joined("A"))
        pad.click(1)
        assertFalse(link.select("B"))
        assertTrue(packets.isEmpty())
        assertTrue(link.select("A"))
        assertFalse(link.joined("B"))
        pad.button(1, true)
        link.clear()
        pad.reset()
        assertTrue(link.select("B"))
        pad.click(1)
        assertFalse(link.joined("A"))
        assertTrue(link.joined("B"))
        pad.click(2)
        assertEquals(listOf("A", "A", "B", "B"), hosts)
        assertEquals(listOf(left, zero, right, zero), packets)
    }

    /** 引导模式只发三字节，主机改变后不能沿用旧协议。 */
    @Test fun bootAndNewSession() {
        link.protocol("A", true)
        connect()
        link.send(MouseReport(1, -128, 4, 1, 1))
        assertEquals(listOf(1, 0, 0), link.snapshot("A").map { it.toInt() })
        link.clear()
        connect()
        link.send(MouseReport(0, wheel = 2))
        assertEquals(listOf(listOf(1, -127, 4), listOf(1, -1, 0), listOf(0, 0, 0),
            listOf(0, 0, 0, 2, 0)), packets)
    }

    /** 中段失败应立即中止分段，不能在链路失败后补发余下位移。 */
    @Test fun stopOnFailure() {
        var attempts = 0
        assertFalse(MouseReport(0, x = 500).send(false) { ++attempts < 2 })
        assertEquals(2, attempts)
    }
}
