package com.remotevoice.app

import android.app.Activity
import android.app.AlertDialog
import android.content.SharedPreferences
import android.content.pm.ActivityInfo
import android.widget.Button

/** 编号沿用 0.3.2 的偏好值，横竖两种锁定均允许翻转 180 度。 */
internal enum class PadDirection(val code: Int, val label: String, val request: Int) {
    SYSTEM(0, "跟随系统", ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED),
    LANDSCAPE(1, "横屏", ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE),
    PORTRAIT(2, "竖屏", ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT);

    companion object {
        fun fromCode(code: Int) = entries.firstOrNull { it.code == code } ?: SYSTEM
    }
}

/** 连接前可预选投屏方向。只有当前模式的设置能旋转页面。 */
internal class PadOrientation(
    private val page: Activity,
    private val prefs: SharedPreferences,
    private val viewing: () -> Boolean,
) {
    private val top = page.findViewById<Button>(R.id.pad_orientation)
    private val preset = page.findViewById<Button>(R.id.pad_projection_orientation)
    private var menu: AlertDialog? = null

    init {
        // 只继承一次，避免之后修改触摸板方向时连带改变投屏方向。
        if (!prefs.contains(PROJECTION)) {
            prefs.edit().putInt(PROJECTION, read(PAD).code).apply()
        }
        top.setOnClickListener { choose(viewing()) }
        preset.setOnClickListener { choose(true) }
        refresh()
    }

    private fun read(key: String) = PadDirection.fromCode(prefs.getInt(key, PadDirection.SYSTEM.code))

    private fun title(projection: Boolean) =
        if (projection) R.string.pad_projection_direction else R.string.pad_direction

    private fun choose(projection: Boolean) {
        val key = if (projection) PROJECTION else PAD
        val choices = PadDirection.entries
        menu = AlertDialog.Builder(page).setTitle(title(projection))
            .setSingleChoiceItems(choices.map { it.label }.toTypedArray(), read(key).ordinal) { dialog, index ->
                dialog.dismiss()
                prefs.edit().putInt(key, choices[index].code).apply()
                refresh()
            }.setNegativeButton("取消", null).setOnDismissListener { menu = null }.show()
    }

    fun dismiss() {
        menu?.dismiss()
    }

    fun refresh() {
        val projection = viewing()
        val selected = if (projection) read(PROJECTION) else read(PAD)
        preset.text = page.getString(R.string.pad_projection_choice, read(PROJECTION).label)
        val label = if (selected == PadDirection.SYSTEM) page.getString(R.string.pad_direction_short) else selected.label
        top.text = page.getString(R.string.pad_direction_button, label)
        top.contentDescription = page.getString(title(projection)) + " · " + selected.label
        if (page.requestedOrientation != selected.request) page.requestedOrientation = selected.request
    }

    private companion object {
        const val PAD = "padOrientation"
        const val PROJECTION = "projectionOrientation"
    }
}
