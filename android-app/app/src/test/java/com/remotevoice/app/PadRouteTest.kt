package com.remotevoice.app

import org.junit.Assert.*
import org.junit.Test

class PadRouteTest {
    private val code = "rip1|quant|192.168.1.17|" + listOf("1", "2", "3").joinToString("|") { it.repeat(64) }

    /** 禁止仅局域网模式悄悄回退到公网，固定策略始终只用一个通道。 */
    @Test fun fixedRouteNeverFallsBack() {
        assertTrue(PadPolicy.LOCAL.candidates(true, false).isEmpty())
        assertEquals(listOf(PadRoute.LAN), PadPolicy.LOCAL.candidates(true, true))
        assertEquals(listOf(PadRoute.RELAY), PadPolicy.SERVER.candidates(true, true))
        assertEquals(listOf(PadRoute.BT), PadPolicy.BLUETOOTH.candidates(false, false))
    }

    /** 只有明确关联蓝牙时才能自动选中。两种网络顺序可以分别固定优先项。 */
    @Test fun prioritiesRespectIdentity() {
        val network = listOf(PadRoute.LAN, PadRoute.RELAY)
        assertEquals(network, PadPolicy.AUTO.candidates(false, true))
        assertEquals(listOf(PadRoute.BT) + network, PadPolicy.AUTO.candidates(true, true))
        assertEquals(network.reversed(), PadPolicy.SERVER_FIRST.candidates(true, true))
        assertEquals(network, PadPolicy.LOCAL_FIRST.candidates(true, true))
        assertEquals(listOf(PadRoute.RELAY), PadPolicy.AUTO.candidates(false, false))
    }

    /** 只允许独立配对码。拒绝非私网地址和不完整字段，允许没有直连地址的中继目标。 */
    @Test fun scopedPairing() {
        assertEquals("quant", PadTarget.parse(code)?.name)
        assertEquals("192.168.1.17", PadTarget.parse(code)?.address)
        assertNull(PadTarget.parse(code.replace("192.168.1.17", "-"))!!.address)
        for (bad in listOf("127.0.0.1", "172.32.0.1", "1.1.1.1", "10.0.0.999", "10.0.0.02", "host")) {
            assertNull(PadTarget.parse(code.replace("192.168.1.17", bad)))
        }
        assertNull(PadTarget.parse(code.dropLast(1)))
        assertNull(PadTarget.parse("rvp://example.org?s=invalid"))
    }
}
