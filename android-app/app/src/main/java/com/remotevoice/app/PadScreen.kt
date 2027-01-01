package com.remotevoice.app

import android.app.Activity
import android.app.AlertDialog
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.view.View
import android.view.WindowManager
import android.widget.Button

/** 只在网络会话内按需取帧。退出、重连和会话切换后绝不自动恢复共享。 */
internal class PadScreen(private val page: Activity, prefs: SharedPreferences, private val resetInput: () -> Unit) {
    private val controls = page.findViewById<View>(R.id.pad_controls)
    private val panel = page.findViewById<View>(R.id.pad_screen)
    private val canvas = page.findViewById<MirrorSurface>(R.id.pad_canvas)
    private val wait = page.findViewById<View>(R.id.pad_wait)
    private val project = page.findViewById<Button>(R.id.pad_project)
    private val pen = page.findViewById<Button>(R.id.pad_pen)
    private var connection: NetworkMouse? = null
    private var serial = 0
    var viewing = false
        private set
    private val orientation = PadOrientation(page, prefs) { viewing }
    private val timeout = Runnable {
        if (viewing) showError("电脑画面更新超时，已返回触摸板。")
    }

    init {
        project.setOnClickListener { if (viewing) stop() else start() }
        pen.setOnClickListener {
            canvas.penOnly = !canvas.penOnly
            updatePen()
        }
        canvas.write = { down, point ->
            if (viewing) connection?.send(PadPacket(if (down) PadPacket.DOWN else PadPacket.UP,
                point.x, point.y, serial))
        }
    }

    fun connect(session: NetworkMouse) {
        connection = session
        project.visibility = View.VISIBLE
    }

    fun disconnect() {
        stop()
        project.visibility = View.GONE
        connection = null
    }

    private fun updatePen() {
        pen.setText(if (canvas.penOnly) R.string.pad_pen else R.string.pad_any)
        pen.setTextColor(page.getColor(if (canvas.penOnly) R.color.rv_amber else R.color.rv_tx))
        pen.contentDescription = if (canvas.penOnly) "仅触控笔，点击允许手指" else "触控笔和手指，点击切换为仅触控笔"
    }

    private fun start() {
        if (connection == null) return
        resetInput()
        serial = serial % 32767 + 1
        viewing = true
        page.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        orientation.refresh()
        controls.visibility = View.GONE
        panel.visibility = View.VISIBLE
        panel.keepScreenOn = true
        wait.visibility = View.VISIBLE
        pen.visibility = View.VISIBLE
        canvas.penOnly = false
        updatePen()
        project.setText(R.string.pad_title)
        request()
    }

    private fun request() {
        panel.removeCallbacks(timeout)
        panel.postDelayed(timeout, 3000)
        connection?.send(PadPacket(PadPacket.FRAME, serial))
    }

    fun picture(session: NetworkMouse, id: Int, bitmap: Bitmap?, error: String?) {
        if (!viewing || session !== connection || id != serial) return
        if (bitmap == null) return showError(error ?: "投屏失败")
        wait.visibility = View.GONE
        canvas.show(bitmap)
        request()
    }

    private fun showError(error: String) {
        stop()
        AlertDialog.Builder(page).setTitle("暂时无法投屏").setMessage(error)
            .setPositiveButton("知道了", null).show()
    }

    fun lift() = canvas.lift()

    fun stop() {
        orientation.dismiss()
        if (!viewing) return
        canvas.show(null)
        connection?.send(PadPacket(PadPacket.END))
        viewing = false
        panel.removeCallbacks(timeout)
        panel.keepScreenOn = false
        panel.visibility = View.GONE
        controls.visibility = View.VISIBLE
        pen.visibility = View.GONE
        project.setText(R.string.pad_project)
        page.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        orientation.refresh()
    }
}
