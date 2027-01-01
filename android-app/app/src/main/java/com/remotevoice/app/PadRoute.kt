package com.remotevoice.app

/** 连接策略只产生已关联目标的候选顺序；成功后不主动切换。 */
internal enum class PadRoute(val title: String) {
    BT("蓝牙"), LAN("局域网"), RELAY("服务器中转")
}

internal enum class PadPolicy(val title: String, vararg val routes: PadRoute) {
    BLUETOOTH("仅蓝牙", PadRoute.BT),
    LOCAL("仅局域网", PadRoute.LAN),
    SERVER("仅服务器中转", PadRoute.RELAY),
    LOCAL_FIRST("局域网优先 → 服务器", PadRoute.LAN, PadRoute.RELAY),
    SERVER_FIRST("服务器优先 → 局域网", PadRoute.RELAY, PadRoute.LAN),
    AUTO("蓝牙优先 → 局域网 → 服务器", PadRoute.BT, PadRoute.LAN, PadRoute.RELAY);

    fun candidates(boundBluetooth: Boolean, hasAddress: Boolean) = routes.filter {
        when (it) {
            PadRoute.BT -> this == BLUETOOTH || boundBluetooth
            PadRoute.LAN -> hasAddress
            PadRoute.RELAY -> true
        }
    }
}

/** 只接受接收器生成的私网地址和指定中继，二维码不能指定任意网址。 */
internal class PadTarget private constructor(
    val name: String, val address: String?, val id: String, val pin: String, val token: String,
) {
    companion object {
        private val hex = Regex("[0-9a-f]{64}")
        private val deviceName = Regex("[a-zA-Z0-9._-]{1,40}")

        fun parse(text: String): PadTarget? {
            if (text.length > 300) return null
            val values = text.split('|')
            if (values.size != 6 || values[0] != "rip1" || !deviceName.matches(values[1]) ||
                !values.drop(3).all(hex::matches)) return null
            val ip = values[2].takeIf { it != "-" }
            if (ip != null && !privateAddress(ip)) return null
            return PadTarget(values[1], ip, values[3], values[4], values[5])
        }

        private fun privateAddress(ip: String): Boolean {
            val bytes = ip.split('.').map {
                val n = it.toIntOrNull() ?: return false
                if (n !in 0..255 || n.toString() != it) return false
                n
            }
            return bytes.size == 4 && (bytes[0] == 10 ||
                bytes[0] == 172 && bytes[1] in 16..31 || bytes[0] == 192 && bytes[1] == 168)
        }
    }
}
