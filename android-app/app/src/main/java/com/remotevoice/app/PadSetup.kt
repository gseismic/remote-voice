package com.remotevoice.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.SharedPreferences
import android.util.AtomicFile
import android.widget.Toast

/** 触摸板的配对资料只在应用私有目录里保存，不经过语音目录。 */
internal class PadSetup(private val page: Activity, private val prefs: SharedPreferences) {
    private val file = AtomicFile(page.filesDir.resolve("touchpad.pair"))
    var computer = runCatching { PadTarget.parse(file.readFully().toString(Charsets.UTF_8).trim()) }.getOrNull()
        private set
    var policy = PadPolicy.entries.find { it.name == prefs.getString("padPolicy", null) }
        ?: if (computer == null) PadPolicy.BLUETOOTH else PadPolicy.LOCAL
        private set
    var bluetooth: String?
        get() = computer?.let { prefs.getString("padBt-" + it.id, null) }
        set(value) { computer?.let { prefs.edit().putString("padBt-" + it.id, value).apply() } }

    fun choose(update: () -> Unit) {
        val modes = PadPolicy.entries
        AlertDialog.Builder(page).setTitle("连接方式与优先顺序")
            .setSingleChoiceItems(modes.map { it.title }.toTypedArray(), policy.ordinal) { dialog, i ->
                policy = modes[i]
                prefs.edit().putString("padPolicy", policy.name).apply()
                dialog.dismiss()
                update()
            }.setNegativeButton("取消", null).show()
    }

    @Suppress("DEPRECATION")
    fun scan() {
        page.startActivityForResult(Intent(page, ScanActivity::class.java)
            .putExtra(ScanActivity.EXTRA_TOUCHPAD, true), SCAN)
    }

    fun confirm(raw: String, update: () -> Unit) {
        val device = PadTarget.parse(raw) ?: return
        val replacement = if (computer == null) "" else "这将替换之前的网络电脑和蓝牙关联。"
        AlertDialog.Builder(page).setTitle("配对 ${device.name}")
            .setMessage("设备编号 ${device.id.takeLast(8)}\n局域网 ${device.address ?: "不可用"}\n$replacement")
            .setNegativeButton("取消", null)
            .setPositiveButton("保存") { _, _ ->
                try {
                    val out = file.startWrite()
                    try {
                        out.write(raw.toByteArray())
                        file.finishWrite(out)
                    } catch (e: Exception) {
                        file.failWrite(out)
                        throw e
                    }
                    bluetooth = null
                    computer = device
                    bluetooth = null
                    if (policy == PadPolicy.BLUETOOTH) {
                        policy = if (device.address != null) PadPolicy.LOCAL else PadPolicy.SERVER
                        prefs.edit().putString("padPolicy", policy.name).apply()
                    }
                    update()
                } catch (_: Exception) {
                    Toast.makeText(page, "无法保存配对，请检查存储空间", Toast.LENGTH_LONG).show()
                }
            }.show()
    }

    companion object { const val SCAN = 22 }
}
