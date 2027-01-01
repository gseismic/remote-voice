package com.remotevoice.app

import android.Manifest
import android.annotation.SuppressLint
import android.annotation.TargetApi
import android.app.Activity
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.TextUtils
import android.view.MotionEvent
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView

/** 语音页只在 API 28 以上启动。每次开始均由用户发起，不持久化设备选择。 */
@TargetApi(28)
@SuppressLint("MissingPermission")
class TouchpadActivity : Activity() {
    private val adapter by lazy { getSystemService(BluetoothManager::class.java)?.adapter }
    private val prefs by lazy { getPreferences(MODE_PRIVATE) }
    private var mouse: HidMouse? = null
    private var resumeStart = false
    private var isResumedPage = false
    private var discoverHint = ""
    private val visibilityExpired = Runnable {
        discoverHint = "如电脑未发现本机，请再次允许发现。"
        if (mouse?.ready == true && mouse?.active == null) render()
    }
    private lateinit var heading: TextView
    private lateinit var status: TextView
    private lateinit var target: TextView
    private lateinit var action: Button
    private lateinit var setup: ScrollView
    private lateinit var controls: View
    private lateinit var stop: Button
    private lateinit var surface: TouchSurface
    private lateinit var devices: LinearLayout
    private lateinit var pairing: View
    private val input = PadInput { if (isResumedPage) mouse?.send(it) }

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (mouse == null) return
            when (intent.action) {
                BluetoothAdapter.ACTION_STATE_CHANGED -> {
                    when (intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, -1)) {
                        BluetoothAdapter.STATE_OFF, BluetoothAdapter.STATE_TURNING_OFF ->
                            finishSession("蓝牙已关闭，请重新开启。")
                    }
                }
                BluetoothDevice.ACTION_BOND_STATE_CHANGED -> render()
            }
        }
    }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        setContentView(R.layout.activity_touchpad)
        heading = findViewById(R.id.pad_heading)
        status = findViewById(R.id.pad_status)
        target = findViewById(R.id.pad_target)
        action = findViewById(R.id.pad_action)
        setup = findViewById(R.id.pad_setup)
        controls = findViewById(R.id.pad_controls)
        stop = findViewById(R.id.pad_stop)
        surface = findViewById(R.id.pad_surface)
        devices = findViewById(R.id.pad_devices)
        pairing = findViewById(R.id.pad_pairing)
        findViewById<Button>(R.id.pad_back).setOnClickListener { finish() }
        stop.setOnClickListener { finishSession() }
        findViewById<Button>(R.id.pad_refresh).setOnClickListener { render() }
        bindKey(R.id.pad_left, PadInput.LEFT)
        bindKey(R.id.pad_right, PadInput.RIGHT)
        val speed = findViewById<SeekBar>(R.id.pad_speed)
        speed.progress = prefs.getInt("speed", 3)
        input.speed = (speed.progress + 1) * 0.5f
        speed.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(view: SeekBar, value: Int, fromUser: Boolean) {
                input.speed = (value + 1) * 0.5f
                if (fromUser) prefs.edit().putInt("speed", value).apply()
            }
            override fun onStartTrackingTouch(view: SeekBar) {}
            override fun onStopTrackingTouch(view: SeekBar) {}
        })
        findViewById<CheckBox>(R.id.pad_reverse).apply {
            isChecked = prefs.getBoolean("reverse", false)
            input.reverseScroll = isChecked
            setOnCheckedChangeListener { _, checked ->
                input.reverseScroll = checked
                prefs.edit().putBoolean("reverse", checked).apply()
            }
        }
        val filter = IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED).apply {
            addAction(BluetoothDevice.ACTION_BOND_STATE_CHANGED)
        }
        // 蓝牙进程发送这两类受系统保护的广播。
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(receiver, filter, RECEIVER_EXPORTED)
        else registerReceiver(receiver, filter)
        finishSession()
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun bindKey(id: Int, bit: Int) {
        findViewById<Button>(id).apply {
            setOnClickListener { if (isResumedPage) input.click(bit) }
            setOnTouchListener { v, event ->
                when (event.actionMasked) {
                    MotionEvent.ACTION_DOWN -> {
                        v.isPressed = true
                        input.button(bit, true)
                    }
                    MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_UP -> {
                        v.isPressed = false
                        input.button(bit, false)
                    }
                }
                true
            }
        }
    }

    private fun resetInput() {
        surface.clear()
        findViewById<Button>(R.id.pad_left).isPressed = false
        findViewById<Button>(R.id.pad_right).isPressed = false
        input.reset()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        resetInput()
    }

    override fun onResume() {
        super.onResume()
        isResumedPage = true
        if (resumeStart) {
            resumeStart = false
            if (mouse == null) startMouse()
        }
        if (mouse != null) render()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus && isResumedPage && mouse?.active != null) resetInput()
    }

    override fun onPause() {
        resetInput()
        surface.input = null
        isResumedPage = false
        super.onPause()
    }

    override fun onStop() {
        finishSession()
        super.onStop()
    }

    override fun onDestroy() {
        unregisterReceiver(receiver)
        super.onDestroy()
    }

    private fun finishSession(message: String? = null) {
        val old = mouse
        mouse = null
        old?.close()
        surface.input = null
        resetInput()
        action.removeCallbacks(visibilityExpired)
        discoverHint = ""
        devices.removeAllViews()
        controls.visibility = View.GONE
        controls.keepScreenOn = false
        setup.visibility = View.VISIBLE
        setup.scrollTo(0, 0)
        pairing.visibility = View.GONE
        stop.visibility = View.INVISIBLE
        target.setText(R.string.pad_bluetooth)
        target.setTextColor(getColor(R.color.rv_tx))
        heading.text = if (message == null) getString(R.string.pad_intro) else "触摸板未开启"
        status.text = message ?: getString(R.string.pad_prompt)
        action.visibility = View.VISIBLE
        action.setText(R.string.pad_enable)
        action.setOnClickListener { enable() }
    }

    private fun permitted() = Build.VERSION.SDK_INT < 31 ||
        (checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED &&
            checkSelfPermission(Manifest.permission.BLUETOOTH_ADVERTISE) == PackageManager.PERMISSION_GRANTED)

    private fun enable() {
        if (Build.VERSION.SDK_INT >= 31 && !permitted()) {
            requestPermissions(arrayOf(Manifest.permission.BLUETOOTH_CONNECT,
                Manifest.permission.BLUETOOTH_ADVERTISE), PERMISSIONS)
        } else startMouse()
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        if (code != PERMISSIONS) return
        if (permitted()) {
            if (isResumedPage) startMouse() else resumeStart = true
        } else {
            finishSession("请在应用权限中允许「附近的设备」，再返回开启触摸板。")
            action.text = "打开应用设置"
            action.setOnClickListener {
                systemDialog(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.parse("package:$packageName")), SETTINGS)
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun systemDialog(intent: Intent, request: Int) {
        try {
            startActivityForResult(intent, request)
        } catch (_: RuntimeException) {
            finishSession("无法打开系统对话框，请在系统设置中检查蓝牙和附近设备权限。")
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(code: Int, result: Int, data: Intent?) {
        super.onActivityResult(code, result, data)
        when (code) {
            ENABLE -> if (result == RESULT_OK) resumeStart = true else finishSession("开启蓝牙后才能连接电脑。")
            SETTINGS -> finishSession()
            DISCOVER -> {
                discoverHint = if (result > 0) "已请求可见 $result 秒，请立即在电脑上搜索。" else "已取消本次配对。"
                action.removeCallbacks(visibilityExpired)
                if (result > 0) action.postDelayed(visibilityExpired, result * 1000L)
                resumeStart = result > 0
            }
        }
    }

    private fun startMouse() {
        if (mouse != null || !isResumedPage) return
        val bt = adapter ?: return finishSession("此设备没有可用的蓝牙适配器。")
        if (!permitted()) return finishSession("请允许附近设备权限后重试。")
        try {
            if (!bt.isEnabled) {
                systemDialog(Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE), ENABLE)
                return
            }
        } catch (_: SecurityException) {
            finishSession("附近设备权限不可用，请重新授权。")
            return
        }
        val session = HidMouse(bt, ::render, ::finishSession)
        mouse = session
        render()
        session.open(this)
    }

    private fun label(device: BluetoothDevice): String =
        "${device.name?.takeIf { it.isNotBlank() } ?: "蓝牙设备"} · ${device.address.takeLast(8)}"

    private fun render() {
        val session = mouse ?: return
        try {
            if (!permitted()) return finishSession("请允许附近设备权限后重试。")
            val host = session.active
            stop.visibility = View.VISIBLE
            controls.visibility = if (host == null) View.GONE else View.VISIBLE
            controls.keepScreenOn = host != null
            setup.visibility = if (host == null) View.VISIBLE else View.GONE
            surface.input = if (host != null && isResumedPage) input else null
            if (host != null) {
                target.text = getString(R.string.pad_active, label(host))
                target.setTextColor(getColor(R.color.rv_green))
                return
            }
            val pending = session.pending
            val incoming = session.incoming
            devices.removeAllViews()
            pairing.visibility = View.GONE
            action.visibility = View.GONE
            when {
                !session.ready -> {
                    heading.text = "正在准备蓝牙鼠标…"
                    status.text = "请保持此页面在前台。"
                }
                pending != null -> {
                    heading.text = "正在连接…"
                    status.text = label(pending)
                }
                incoming != null -> {
                    heading.text = "确认要控制的电脑"
                    status.text = label(incoming)
                    action.visibility = View.VISIBLE
                    action.text = "开始控制"
                    action.setOnClickListener { if (mouse === session) session.select(incoming) }
                }
                else -> showDevices(session)
            }
        } catch (_: SecurityException) {
            finishSession("附近设备权限不可用，请重新授权。")
        }
    }

    private fun showDevices(session: HidMouse) {
        val bt = adapter ?: return
        heading.text = "连接电脑"
        status.text = listOf(
            "首次连接时，允许电脑发现本机，再从电脑的蓝牙设置添加「${bt.name ?: "此手机"}」，核对两端配对提示。",
            "已配对可直接点选下方设备。",
            discoverHint,
        ).filter { it.isNotEmpty() }.joinToString("\n\n")
        action.visibility = View.VISIBLE
        action.setText(R.string.pad_discover)
        action.setOnClickListener {
            systemDialog(Intent(BluetoothAdapter.ACTION_REQUEST_DISCOVERABLE)
                .putExtra(BluetoothAdapter.EXTRA_DISCOVERABLE_DURATION, 120), DISCOVER)
        }
        pairing.visibility = View.VISIBLE
        // 设备名来自蓝牙服务，同一轮仅查询一次。
        for ((device, name) in bt.bondedDevices.map { it to label(it) }.sortedBy { it.second }) {
            devices.addView(Button(this).apply {
                isAllCaps = false
                isSingleLine = true
                ellipsize = TextUtils.TruncateAt.MIDDLE
                text = name
                setOnClickListener { if (mouse === session) session.select(device) }
            })
        }
        if (devices.childCount == 0) devices.addView(TextView(this).apply {
            text = "还没有已配对设备。配对后可点「刷新」。"
            setTextColor(getColor(R.color.rv_tx2))
        })
    }

    private companion object {
        const val PERMISSIONS = 10
        const val ENABLE = 11
        const val DISCOVER = 12
        const val SETTINGS = 13
    }
}
