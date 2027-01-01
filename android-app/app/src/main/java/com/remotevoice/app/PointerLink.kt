package com.remotevoice.app

/** 连接可能由对端发起。只有本次明确选择的主机能得到输入，断开后不重放。 */
internal class PointerLink<T : Any>(private val write: (T, ByteArray) -> Boolean) {
    var selected: T? = null
        private set
    var connected: T? = null
        private set
    val active: T? get() = connected?.takeIf { it == selected }
    private var bootHost: T? = null
    private var buttons = 0

    fun select(device: T): Boolean {
        if (selected != null || (connected != null && connected != device)) return false
        selected = device
        return true
    }

    fun joined(device: T): Boolean {
        if ((selected != null && selected != device) ||
            (connected != null && connected != device)) return false
        connected = device
        return true
    }

    fun protocol(device: T, boot: Boolean) {
        if (device == connected || (connected == null && (selected == null || selected == device))) {
            bootHost = device.takeIf { boot }
        }
    }

    fun snapshot(device: T): ByteArray {
        val data = ByteArray(if (bootHost == device) 3 else 5)
        if (device == active) data[0] = buttons.toByte()
        return data
    }

    fun send(event: MouseReport): Boolean {
        val host = active ?: return true
        buttons = event.buttons
        return event.send(bootHost == host) { write(host, it) }
    }

    fun clear() {
        val host = active
        val boot = bootHost == host
        selected = null
        connected = null
        bootHost = null
        buttons = 0
        if (host != null) MouseReport(0).send(boot) { write(host, it) }
    }
}
