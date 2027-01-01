package com.remotevoice.app

/**
 * 一份目录内的显示名。保留完整 ID 作键，短编号只用于给人核对。
 * 不修改原名，离线条目和在线条目一起参与重名判断。
 */
internal class DesktopNames(names: Map<String, String>) {
    private val labels = buildMap {
        val groups = names.keys.groupBy { names.getValue(it).trim().ifBlank { "电脑" } }
        for ((name, ids) in groups) {
            if (ids.size == 1 && names.getValue(ids.first()).isNotBlank()) {
                put(ids.first(), name)
                continue
            }
            // 末六位可能重复，逐位延长直至组内唯一。键来自 Map，完整 ID 必然不同。
            var length = 6
            while (ids.distinctBy { it.takeLast(length) }.size < ids.size) length++
            for (id in ids) put(id, "$name · ${id.takeLast(length)}")
        }
    }

    operator fun get(deviceId: String): String =
        labels[deviceId] ?: if (deviceId.isEmpty()) "电脑" else "电脑 · ${deviceId.takeLast(6)}"
}
