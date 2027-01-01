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
import android.widget.Toast

/** 触摸板在 API 28 以上可用。保存策略和网络配对，每次控制均由用户发起。 */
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
    private lateinit var screen: PadScreen
    private lateinit var devices: LinearLayout
    private lateinit var pairing: View
    private val pairingSetup by lazy { PadSetup(this, prefs) }
    private var network: NetworkMouse? = null
    private var online = false
    private var candidates = emptyList<PadRoute>()
    private val failures = mutableListOf<String>()
    private var automaticBt: BluetoothDevice? = null
    private lateinit var options: View
    private lateinit var policy: Button
    private lateinit var bind: Button
    private val input = PadInput {
        if (isResumedPage && !screen.viewing) {
            if (online) network?.send(it) else mouse?.send(it)
        }
    }

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (mouse == null) return
            when (intent.action) {
                BluetoothAdapter.ACTION_STATE_CHANGED -> {
                    when (intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, -1)) {
                        BluetoothAdapter.STATE_OFF, BluetoothAdapter.STATE_TURNING_OFF ->
                            bluetoothFailure("蓝牙已关闭，请重新开启。")
                    }
                }
                BluetoothDevice.ACTION_BOND_STATE_CHANGED -> render()
            }
        }
    }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        setContentView(R.layout.activity_touchpad)
        options = findViewById(R.id.pad_options)
        policy = findViewById(R.id.pad_policy)
        bind = findViewById(R.id.pad_bind)
        policy.setOnClickListener { pairingSetup.choose { finishSession() } }
        bind.setOnClickListener { bindBluetooth() }
        findViewById<Button>(R.id.pad_scan).setOnClickListener { pairingSetup.scan() }
        heading = findViewById(R.id.pad_heading)
        status = findViewById(R.id.pad_status)
        target = findViewById(R.id.pad_target)
        action = findViewById(R.id.pad_action)
        setup = findViewById(R.id.pad_setup)
        controls = findViewById(R.id.pad_controls)
        stop = findViewById(R.id.pad_stop)
        surface = findViewById(R.id.pad_surface)
        screen = PadScreen(this, prefs, ::resetInput)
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
        screen.lift()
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
        if (online) surface.input = input
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus && isResumedPage && (mouse?.active != null || online)) resetInput()
    }

    override fun onPause() {
        screen.stop()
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
        screen.disconnect()
        candidates = emptyList()
        automaticBt = null
        online = false
        network?.close()
        network = null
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
        target.setText(R.string.pad_title)
        target.setTextColor(getColor(R.color.rv_tx))
        val device = pairingSetup.computer
        val mode = pairingSetup.policy
        val btOnly = mode == PadPolicy.BLUETOOTH
        options.visibility = View.VISIBLE
        findViewById<Button>(R.id.pad_projection_orientation).visibility = if (btOnly) View.GONE else View.VISIBLE
        policy.text = getString(R.string.pad_policy, mode.title)
        bind.visibility = if (mode == PadPolicy.AUTO && device != null) View.VISIBLE else View.GONE
        bind.text = pairingSetup.bluetooth?.let { "已关联蓝牙 · ${it.takeLast(8)}　修改" } ?: "未关联蓝牙，自动跳过　关联"
        heading.text = when {
            btOnly -> getString(R.string.pad_intro)
            device == null -> "配对 Linux 电脑"
            else -> getString(R.string.pad_network_target, device.name, device.id.takeLast(8))
        }
        status.text = message ?: when {
            btOnly -> getString(R.string.pad_prompt)
            device == null -> "请打开电脑的 Remote Input 触摸板，显示配对码并用手机扫码。"
            else -> "局域网  ${device.address ?: "未设置"}\n" + when {
                mode == PadPolicy.LOCAL -> "仅在本地网络连接，不经过服务器。"
                mode == PadPolicy.SERVER -> "仅使用服务器中转，输入经过端到端加密。"
                else -> "按所选顺序连接，允许通过公网服务器中转。"
            }
        }
        action.visibility = if (device == null && !btOnly) View.GONE else View.VISIBLE
        action.text = if (btOnly) "开启蓝牙触摸板" else "连接电脑"
        action.setOnClickListener {
            if (btOnly) enable() else startRoutes()
        }
    }

    private fun bindBluetooth() {
        if (!permitted()) {
            Toast.makeText(this, "请先用「仅蓝牙」完成授权和系统配对", Toast.LENGTH_LONG).show()
            return
        }
        val list = runCatching { adapter?.bondedDevices?.toList().orEmpty() }.getOrDefault(emptyList())
        val names = list.map { label(it) } + "解除关联，跳过蓝牙"
        android.app.AlertDialog.Builder(this).setTitle("只关联同一台电脑的蓝牙")
            .setItems(names.toTypedArray()) { _, index ->
                pairingSetup.bluetooth = list.getOrNull(index)?.address
                finishSession()
            }.setNegativeButton("取消", null).show()
    }

    private fun startRoutes() {
        val device = pairingSetup.computer ?: return
        failures.clear()
        val address = pairingSetup.bluetooth
        automaticBt = if (pairingSetup.policy == PadPolicy.AUTO && address != null && permitted()) {
            runCatching {
                adapter?.takeIf { it.isEnabled }?.bondedDevices?.firstOrNull { it.address == address }
            }.getOrNull()
        } else null
        candidates = pairingSetup.policy.candidates(automaticBt != null, device.address != null)
        nextRoute()
    }

    private fun nextRoute() {
        if (!isResumedPage) return finishSession()
        val device = pairingSetup.computer ?: return finishSession()
        val route = candidates.firstOrNull() ?: return finishSession(
            failures.joinToString("\n").ifEmpty { "配对码没有局域网地址，请重新扫码或选择服务器。" })
        candidates = candidates.drop(1)
        options.visibility = View.GONE
        setup.visibility = View.VISIBLE
        controls.visibility = View.GONE
        controls.keepScreenOn = false
        action.visibility = View.GONE
        stop.visibility = View.VISIBLE
        target.setText(R.string.pad_title)
        target.setTextColor(getColor(R.color.rv_tx))
        heading.text = getString(R.string.pad_connecting, route.title)
        val lines = failures + device.name
        status.text = lines.joinToString(separator = "\n")
        if (route == PadRoute.BT) {
            startMouse()
            return
        }
        val connection = NetworkMouse(route, device, { session ->
            if (session === network) {
                online = true
                screen.connect(session)
                setup.visibility = View.GONE
                controls.visibility = View.VISIBLE
                controls.keepScreenOn = true
                surface.input = if (isResumedPage) input else null
                target.text = getString(R.string.pad_network_target, device.name, route.title)
                target.setTextColor(getColor(R.color.rv_green))
            }
        }, { session, message, retry ->
            if (session === network) {
                val wasViewing = screen.viewing
                screen.disconnect()
                online = false
                network = null
                surface.input = null
                resetInput()
                failures.add("${route.title} · $message")
                if (wasViewing) failures.add("投屏已结束，请确认电脑已更新接收器后重新连接。")
                if (retry && !wasViewing) nextRoute() else finishSession(failures.joinToString("\n"))
            }
        }, screen::picture)
        network = connection
        connection.start()
    }

    private fun bluetoothFailure(message: String) {
        if (automaticBt == null) return finishSession(message)
        automaticBt = null
        mouse?.close()
        mouse = null
        surface.input = null
        resetInput()
        failures.add("蓝牙 · $message")
        nextRoute()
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
            PadSetup.SCAN -> if (result == RESULT_OK) {
                data?.getStringExtra(ScanActivity.EXTRA_PAYLOAD)?.let { raw ->
                    pairingSetup.confirm(raw) { finishSession() }
                }
            }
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
        val bt = adapter ?: return bluetoothFailure("此设备没有可用的蓝牙适配器。")
        if (!permitted()) return bluetoothFailure("请允许附近设备权限后重试。")
        try {
            if (!bt.isEnabled) {
                if (automaticBt != null) return bluetoothFailure("蓝牙已关闭。")
                systemDialog(Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE), ENABLE)
                return
            }
        } catch (_: SecurityException) {
            bluetoothFailure("附近设备权限不可用，请重新授权。")
            return
        }
        options.visibility = View.GONE
        val session = HidMouse(bt, ::render, ::bluetoothFailure)
        mouse = session
        render()
        session.open(this)
    }

    private fun label(device: BluetoothDevice): String =
        "${device.name?.takeIf { it.isNotBlank() } ?: "蓝牙设备"} · ${device.address.takeLast(8)}"

    private fun render() {
        val session = mouse ?: return
        try {
            if (!permitted()) return bluetoothFailure("请允许附近设备权限后重试。")
            val expected = automaticBt
            if (expected != null && session.ready && session.active == null && session.pending == null) {
                if (session.incoming != null && session.incoming != expected) {
                    bluetoothFailure("当前蓝牙设备与关联电脑不同")
                } else session.select(expected)
                return
            }
            val host = session.active
            stop.visibility = View.VISIBLE
            controls.visibility = if (host == null) View.GONE else View.VISIBLE
            controls.keepScreenOn = host != null
            setup.visibility = if (host == null) View.VISIBLE else View.GONE
            surface.input = if (host != null && isResumedPage) input else null
            if (host != null) {
                target.text = getString(R.string.pad_active, "蓝牙 · ${label(host)}")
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
            bluetoothFailure("附近设备权限不可用，请重新授权。")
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
