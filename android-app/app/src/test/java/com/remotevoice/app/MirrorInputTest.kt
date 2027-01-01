package com.remotevoice.app

import org.junit.Assert.*
import org.junit.Test

class MirrorInputTest {
    @Test fun landscapeLetterbox() {
        val r = DesktopRect.fit(2000, 900, 1280, 720)!!
        assertNull(r.map(199f, 500f))
        assertNull(r.map(1801f, 500f))
        assertEquals(DesktopRect.Point(0, 0), r.map(200f, 0f))
        assertEquals(DesktopRect.Point(32767, 32767), r.map(1800f, 900f))
        assertEquals(DesktopRect.Point(16384, 16384), r.map(1000f, 450f))
    }

    @Test fun portraitLetterboxAndEmptyFrame() {
        val r = DesktopRect.fit(900, 1600, 1440, 900)!!
        assertNull(r.map(450f, 500f))
        assertNull(r.map(450f, 1200f))
        assertEquals(DesktopRect.Point(16384, 16384), r.map(450f, 800f))
        assertNull(DesktopRect.fit(0, 10, 400, 400))
        assertNull(DesktopRect.fit(10, 10, 0, 0))
    }

    @Test fun networkEncodingAndIdle() {
        val down = PadPacket(PadPacket.DOWN, 32767, 2, 14)
        assertArrayEquals(byteArrayOf(33, 127, -1, 0, 2, 0, 14, 0, 0), down.bytes())
        assertEquals(PadPacket(PadPacket.IDLE), down.heartbeat())
        assertEquals(PadPacket(0), PadPacket(PadPacket.END).heartbeat())
        val relative = PadPacket.relative(MouseReport(1, -2, 3, -4, 5))
        assertArrayEquals(byteArrayOf(1, -1, -2, 0, 3, -1, -4, 0, 5), relative.bytes())
        assertEquals(PadPacket(1), relative.heartbeat())
    }
}
