package com.remotevoice.app

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.TextUtils
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast

/**
 * 主界面（协议 v4 服务器密码 + 电脑目录）：
 * - 状态胶囊 = 服务器连通开关（登录会话）：点按连接/停止/重试；
 * - 电脑列表（服务器 LIST 目录，离线也可见）：在线可点「连接」，已连接高亮，长按断开；
 * - 中央控制区显示当前控制目标的波形/计时；左右滑动在已连接的电脑间切换；
 * - PTT 底部大按钮按住说话（只发给当前控制目标）。
 */
class MainActivity : Activity() {

    private lateinit var prefs: SharedPreferences
    private lateinit var led: View
    private lateinit var textStatus: TextView
    private lateinit var textSub: TextView
    private lateinit var bigState: View
    private lateinit var bigT1: TextView
    private lateinit var bigT2: TextView
    private lateinit var spin: View
    private lateinit var liveBox: View
    private lateinit var wave: WaveView
    private lateinit var textTimer: TextView
    private lateinit var textFrames: TextView
    private lateinit var errPanel: View
    private lateinit var textErr: TextView
    private lateinit var btnRetry: Button
    private lateinit var btnRetrust: Button
    private lateinit var btnStop: Button
    private lateinit var macsRow: LinearLayout
    private lateinit var pttBtn: Button
    private val pollHandler = Handler(Looper.getMainLooper())
    private var permissionRequestInFlight = false
    private var lastMacsRevision = -1L
    // 滑动顺序取自实际显示的列表，不能跟随各台电脑成功建桥的先后顺序。
    private var displayedServerId = ""
    private var displayedConnected = emptyList<String>()
    private lateinit var gestureDetector: GestureDetector

    private val pollTask = object : Runnable {
        override fun run() {
            render()
            pollHandler.postDelayed(this, 500)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefs = getSharedPreferences(AudioStreamService.PREFS, MODE_PRIVATE)
        setContentView(R.layout.activity_main)

        led = findViewById(R.id.led)
        textStatus = findViewById(R.id.text_status)
        textSub = findViewById(R.id.text_sub)
        bigState = findViewById(R.id.big_state)
        bigT1 = findViewById(R.id.big_t1)
        bigT2 = findViewById(R.id.big_t2)
        spin = findViewById(R.id.spin)
        liveBox = findViewById(R.id.live_box)
        wave = findViewById(R.id.wave)
        textTimer = findViewById(R.id.text_timer)
        textFrames = findViewById(R.id.text_frames)
        errPanel = findViewById(R.id.err_panel)
        textErr = findViewById(R.id.text_err)
        btnRetry = findViewById(R.id.btn_retry)
        btnRetrust = findViewById(R.id.btn_retrust)
        btnStop = findViewById(R.id.btn_stop_service)
        macsRow = findViewById(R.id.devices_row)
        pttBtn = findViewById(R.id.btn_ptt)
        // 主界面顶部常驻显示版本号，直接取构建配置，避免与应用版本脱节（PLAN-049）
        findViewById<TextView>(R.id.text_version).text =
            getString(R.string.version_badge, BuildConfig.VERSION_NAME, BuildConfig.VERSION_CODE)

        renderMacs()

        // 状态胶囊 = 服务器连接开关：点按连接/停止（错误态点按语义是重试，见 toggleService）
        findViewById<View>(R.id.status_capsule).setOnClickListener { toggleService() }
        btnRetry.setOnClickListener { toggleService() }
        btnStop.setOnClickListener { stopStreamingService() }
        // 证书更换恢复：清记录并重连（PLAN-025）
        btnRetrust.setOnClickListener {
            AudioStreamService.retrustAndRestart(this)
            Toast.makeText(this, "正在重新连接并核对证书", Toast.LENGTH_SHORT).show()
        }
        findViewById<View>(R.id.btn_settings).setOnClickListener {
            startActivity(Intent(this, SettingsActivity::class.java))
        }

        findViewById<View>(R.id.btn_touchpad).setOnClickListener {
            if (android.os.Build.VERSION.SDK_INT >= 28) {
                startActivity(Intent(this, TouchpadActivity::class.java))
            } else {
                Toast.makeText(this, "蓝牙触摸板需要 Android 9 或更高版本", Toast.LENGTH_LONG).show()
            }
        }

        // 左右滑动切换已连接的电脑（零依赖：GestureDetector fling）
        gestureDetector = GestureDetector(this, object : GestureDetector.SimpleOnGestureListener() {
            private var swipeRevision = -1L

            override fun onDown(e: MotionEvent): Boolean {
                swipeRevision = lastMacsRevision
                return true
            }

            override fun onFling(
                e1: MotionEvent?,
                e2: MotionEvent,
                velocityX: Float,
                velocityY: Float,
            ): Boolean {
                if (e1 == null) return false
                val dx = e2.x - e1.x
                if (kotlin.math.abs(dx) < 80 || kotlin.math.abs(velocityX) < 600) return false
                if (kotlin.math.abs(velocityY) > kotlin.math.abs(velocityX)) return false
                val status = AudioStreamService.Status
                if (swipeRevision != status.macsRevision || swipeRevision != lastMacsRevision) {
                    refreshSelection()
                    return true
                }
                val connected = displayedConnected
                val current = status.activeMacId
                val index = connected.indexOf(current)
                if (connected.isEmpty() || (connected.size == 1 && index >= 0)) return false
                val next = when {
                    index < 0 -> if (dx < 0) connected.first() else connected.last()
                    dx < 0 -> connected[(index + 1) % connected.size]
                    else -> connected[(index - 1 + connected.size) % connected.size]
                }
                selectDesktop(displayedServerId, next)
                return true
            }
        })
        liveBox.setOnTouchListener { _, ev ->
            gestureDetector.onTouchEvent(ev)
            true
        }
        bigState.setOnTouchListener { _, ev ->
            gestureDetector.onTouchEvent(ev)
            true
        }

        // PTT：按下即传、松开即停
        pttBtn.setOnTouchListener { _, ev ->
            when (ev.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    pttBtn.isPressed = true
                    val svc = AudioStreamService.instance
                    if (svc == null) {
                        if (hasRelayPassword()) {
                            if (AudioStreamService.Status.state != StatusState.ERROR) {
                                maybeAutoStart()
                            }
                            Toast.makeText(this, "连接中，稍候再按住说话", Toast.LENGTH_SHORT).show()
                        } else {
                            Toast.makeText(this, R.string.ptt_pairing_required, Toast.LENGTH_SHORT).show()
                        }
                    } else {
                        svc.setTalking(true)
                        render()
                    }
                    true
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    pttBtn.isPressed = false
                    AudioStreamService.instance?.setTalking(false)
                    render()
                    true
                }
                else -> false
            }
        }
    }

    // ---- 渲染（500ms 轮询 + 状态驱动） ----

    private fun serverDisplay(): String {
        val s = ServerStore(this).active() ?: return AudioStreamService.DEFAULT_SERVER
        return s.address()
    }

    private fun hasRelayPassword(store: ServerStore = ServerStore(this)): Boolean =
        store.active()?.configured == true

    private fun render() {
        val st = AudioStreamService.Status
        val store = ServerStore(this)
        val macs = store.macCache()
        val unpaired = AudioStreamService.instance == null && !hasRelayPassword(store)
        if (st.macsRevision != lastMacsRevision || store.activeId() != displayedServerId) renderMacs()
        val name = macs.desktopNames(st.activeMacId, st.peerName)[st.activeMacId]
        val target = if (st.activeMacId.isEmpty()) serverDisplay() else name
        val waitingForMac = st.state == StatusState.WAIT_PEER && st.activeMacId.isNotEmpty()
        val waitingForBusyMac = st.state == StatusState.WAIT_BUSY
        val autoReconnect = autoReconnectEnabled()
        val showError = !unpaired && st.state == StatusState.ERROR
        val certPending = showError && st.certChangePending
        val disconnected = !showError && (st.state == StatusState.DISCONNECTED ||
            (st.serverNeedsRetry && st.state != StatusState.STREAMING))
        btnStop.visibility = if (AudioStreamService.instance != null && needsManualRetry()) {
            View.VISIBLE
        } else View.GONE
        val noMacOnline = st.serverOnline && st.macDirectoryLoaded && st.activeMacId.isEmpty() &&
            macs.none { it.online }

        // 状态胶囊：服务器连通标记（登录会话）为主行，副行显示当前电脑状态
        val (main, sub, color) = when {
            unpaired -> Triple(getString(R.string.status_unpaired), serverDisplay(), COLOR_GRAY)
            certPending -> Triple("服务器证书已更换 · 请确认", serverDisplay(), COLOR_RED)
            st.state == StatusState.ERROR ->
                Triple("连接失败 · 点按重试", target, COLOR_RED)
            disconnected -> Triple("连接已断开 · 点按重试", target, COLOR_AMBER)
            waitingForBusyMac -> Triple(
                if (autoReconnect) "等待电脑空闲 · 自动重连" else "等待电脑空闲 · 点按重试",
                name, COLOR_AMBER,
            )
            waitingForMac -> Triple(
                if (autoReconnect) "等待电脑上线 · 自动重连" else "等待电脑上线 · 点按重试",
                name, COLOR_AMBER,
            )
            st.state == StatusState.STREAMING -> {
                val title = if (st.talking) "正在传输 · $name" else "已就绪 · $name"
                val subtitle = when {
                    st.serverNeedsRetry -> "目录连接已断开 · 点按重试"
                    st.talking -> "服务器：${serverDisplay()}"
                    else -> "按住下方按钮开始说话"
                }
                Triple(title, subtitle, COLOR_GREEN)
            }
            st.state == StatusState.CONNECTING && st.activeMacId.isNotEmpty() ->
                Triple("正在连接 · $name", serverDisplay(), COLOR_BLUE)
            noMacOnline -> Triple("没有电脑在线", serverDisplay(), COLOR_AMBER)
            st.serverOnline -> when (st.state) {
                StatusState.WAIT_PEER ->
                    Triple("已连服务器 · 未选电脑", "在下方列表点一台电脑连接", COLOR_AMBER)
                else ->
                    Triple("服务器正常", serverDisplay(), COLOR_GREEN)
            }
            AudioStreamService.instance != null ->
                Triple("连接服务器…", serverDisplay(), COLOR_BLUE)
            else ->
                Triple(getString(R.string.status_default), "服务器：${serverDisplay()}", COLOR_GRAY)
        }
        textStatus.text = main
        textSub.text = sub
        led.background.mutate().setTint(color)

        // 中央态区
        val live = st.state == StatusState.STREAMING
        val showBig = !showError && (unpaired || disconnected || st.state == StatusState.STOPPED ||
            st.state.waitingForTarget || (st.serverOnline && st.activeMacId.isEmpty()))
        bigState.visibility = if (showBig) View.VISIBLE else View.GONE
        if (showBig) {
            if (unpaired) {
                bigT1.text = "扫码连接电脑"
                bigT2.text = "在电脑上点「允许远程语音」，再扫码"
            } else if (disconnected) {
                bigT1.setText(R.string.big_disconnected_t1)
                bigT2.setText(R.string.big_disconnected_t2)
            } else if (st.state == StatusState.STOPPED) {
                bigT1.setText(R.string.big_idle_t1)
                bigT2.setText(R.string.big_idle_t2)
            } else if (waitingForBusyMac) {
                bigT1.text = "等待空闲 · $name"
                bigT2.text = if (autoReconnect) "原会话结束后会自动连接" else "原会话结束后点按状态栏重试"
            } else if (waitingForMac || noMacOnline) {
                bigT1.text = if (waitingForMac) "等待上线 · $name" else "没有电脑在线"
                bigT2.text = DESKTOP_START_HINT
            } else {
                bigT1.text = if (macs.isEmpty()) "扫码连接电脑" else "选择一台电脑"
                bigT2.text = if (macs.isEmpty()) "点「扫码配对」" else "点一台电脑连接，或扫描配对码"
            }
        }
        spin.visibility = if (!live && !showBig && !showError && AudioStreamService.instance != null) {
            View.VISIBLE
        } else View.GONE
        errPanel.visibility = if (showError) View.VISIBLE else View.GONE
        if (showError) textErr.text = st.text
        // 证书更换态：重试按钮换成「重新信任并重连」（普通重试无法自愈，必须清记录）
        btnRetrust.visibility = if (certPending) View.VISIBLE else View.GONE
        btnRetry.visibility = if (certPending) View.GONE else View.VISIBLE

        liveBox.visibility = if (live) View.VISIBLE else View.GONE
        wave.setActive(live && st.talking)
        if (live) {
            val sec = if (st.startedAt > 0) {
                ((SystemClock.elapsedRealtime() - st.startedAt) / 1000).toInt()
            } else 0
            textTimer.text = "%02d:%02d".format(sec / 60, sec % 60)
            textFrames.text = getString(R.string.frame_total, st.framesSent)
        }
    }

    // ---- 电脑列表（服务器目录） ----

    private fun refreshSelection() {
        renderMacs()
        render()
        Toast.makeText(this, "电脑列表已更新，请重新选择", Toast.LENGTH_SHORT).show()
    }

    private fun renderMacs() {
        macsRow.removeAllViews()
        val store = ServerStore(this)
        val macs = if (hasRelayPassword(store)) store.macCache() else emptyList()
        val st = AudioStreamService.Status
        val states = st.bridgeStates
        val serverId = store.activeId()
        val names = macs.desktopNames(st.activeMacId, st.peerName)
        val revision = st.macsRevision
        lastMacsRevision = revision
        displayedServerId = serverId
        displayedConnected = macs.map { it.deviceId }.filter { states[it] == StatusState.STREAMING }
        for (m in macs) {
            val isConnected = states[m.deviceId] == StatusState.STREAMING
            val isActive = isConnected && m.deviceId == st.activeMacId
            val busy = st.macDirectoryLoaded && m.busy
            val online = st.macDirectoryLoaded && m.online
            val marker = when {
                isActive -> "◉ "
                isConnected -> "● 切换 · "
                busy -> "⧖ "
                online -> "○ "
                else -> "· "
            }
            val chip = TextView(this).apply {
                text = marker + names[m.deviceId]
                isSingleLine = true
                ellipsize = TextUtils.TruncateAt.MIDDLE
                maxWidth = (resources.displayMetrics.widthPixels * 0.8f).toInt()
                setCompoundDrawablesRelativeWithIntrinsicBounds(R.drawable.ic_computer, 0, 0, 0)
                compoundDrawablePadding = (4 * resources.displayMetrics.density).toInt()
                val description = when {
                    isActive -> "当前电脑，长按断开"
                    isConnected -> "已连接，点按切换，长按断开"
                    busy -> "占用中"
                    !st.macDirectoryLoaded -> "点按连接"
                    online -> "在线，点按连接"
                    else -> "离线"
                }
                contentDescription = "${names[m.deviceId]}，$description"
                textSize = 12.5f
                setTextColor(
                    when {
                        isActive -> COLOR_GREEN
                        isConnected -> COLOR_GREEN
                        busy -> COLOR_AMBER
                        online -> COLOR_TX
                        else -> COLOR_TX2
                    }
                )
                setBackgroundResource(
                    when {
                        isActive -> R.drawable.chip_active
                        online || isConnected -> R.drawable.chip
                        else -> R.drawable.chip_add
                    }
                )
                setPadding(28, 14, 28, 14)
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                ).apply { marginEnd = 16 }
            }
            chip.setOnClickListener {
                // 轮询前桥接可能已变化。旧按钮不能把按住操作交给已变化的目录。
                when {
                    store.activeId() != serverId || revision != st.macsRevision -> refreshSelection()
                    isConnected || !st.macDirectoryLoaded -> selectDesktop(serverId, m.deviceId)
                    busy -> Toast.makeText(this, "${names[m.deviceId]} 正被其他会话使用", Toast.LENGTH_SHORT).show()
                    online -> selectDesktop(serverId, m.deviceId)
                    else -> Toast.makeText(this, DESKTOP_START_HINT, Toast.LENGTH_LONG).show()
                }
            }
            if (states.containsKey(m.deviceId)) {
                chip.setOnLongClickListener {
                    if (store.activeId() != serverId || revision != st.macsRevision) {
                        refreshSelection()
                    } else {
                        AudioStreamService.instance?.disconnectDesktop(serverId, m.deviceId)
                        render()
                    }
                    true
                }
            }
            macsRow.addView(chip)
        }
        val add = TextView(this).apply {
            text = "扫码配对"
            textSize = 12.5f
            setTextColor(COLOR_TX2)
            setBackgroundResource(R.drawable.chip_add)
            setPadding(28, 14, 28, 14)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { marginEnd = 16 }
        }
        add.setOnClickListener { openPairingScanner() }
        add.setOnLongClickListener { showAddServerDialog(); true }
        macsRow.addView(add, 0)
    }

    // ---- 连接动作 ----

    /** 点选和滑动共用同一条路径。服务确认选择后再显示切换结果。 */
    private fun selectDesktop(serverId: String, deviceId: String) {
        val store = ServerStore(this)
        if (store.activeId() != serverId) return
        val service = AudioStreamService.instance
        if (service == null) {
            if (!hasRelayPassword(store)) {
                openPairingScanner()
                return
            }
            store.selectMac(deviceId, serverId)
            prefs.edit().putBoolean(AudioStreamService.KEY_USER_STOPPED, false).apply()
            maybeAutoStart(force = true)
        } else if (!service.selectDesktop(serverId, deviceId)) {
            render()
            return
        }
        val st = AudioStreamService.Status
        val name = store.macCache(serverId).desktopNames(st.activeMacId, st.peerName)[deviceId]
        val message = when (st.bridgeStates[deviceId]) {
            StatusState.STREAMING -> "已切换到 $name"
            StatusState.WAIT_PEER -> "等待上线 · $name"
            StatusState.WAIT_BUSY -> "等待空闲 · $name"
            else -> "正在连接 · $name"
        }
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
        render()
    }

    private fun toggleService() {
        val st = AudioStreamService.Status
        val running = AudioStreamService.instance != null
        if (!running && !hasRelayPassword()) {
            openPairingScanner()
            return
        }
        if (st.certChangePending) return
        if (!running) {
            prefs.edit().putBoolean(AudioStreamService.KEY_USER_STOPPED, false).apply()
            maybeAutoStart(force = true)
            Toast.makeText(this, R.string.service_started, Toast.LENGTH_SHORT).show()
        } else if (needsManualRetry()) {
            prefs.edit().putBoolean(AudioStreamService.KEY_USER_STOPPED, false).apply()
            startService(Intent(this, AudioStreamService::class.java).setAction(AudioStreamService.ACTION_RETRY))
        } else {
            stopStreamingService()
        }
    }

    private fun needsManualRetry(): Boolean {
        val st = AudioStreamService.Status
        return st.serverNeedsRetry || st.state == StatusState.ERROR ||
            (st.activeMacId.isNotEmpty() && st.state.needsRetry(autoReconnectEnabled()))
    }

    private fun stopStreamingService() {
        prefs.edit().putBoolean(AudioStreamService.KEY_USER_STOPPED, true).apply()
        startService(Intent(this, AudioStreamService::class.java).setAction(AudioStreamService.ACTION_STOP))
        Toast.makeText(this, R.string.toast_stopped, Toast.LENGTH_SHORT).show()
    }

    private fun autoReconnectEnabled(): Boolean =
        prefs.getBoolean(AudioStreamService.KEY_AUTO_RECONNECT, true)

    // ---- 添加服务器（手动 / 扫码） ----

    private fun showAddServerDialog() {
        val address = EditText(this).apply {
            hint = "服务器地址（HTTPS 或 IP:端口）"
            setText(serverDisplay())
            setSingleLine(true)
        }
        val password = EditText(this).apply {
            hint = "服务器密码（仅共享目录需要）"
            setSingleLine(true)
        }
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(48, 24, 48, 8)
            addView(address)
            addView(password)
        }
        AlertDialog.Builder(this)
            .setTitle("添加服务器")
            .setView(box)
            .setPositiveButton("保存") { _, _ ->
                val parsed = ConfigParser.parse(address.text.toString().trim())
                val pwd = password.text.toString().trim()
                if (parsed == null) {
                    Toast.makeText(this, R.string.toast_addr_bad, Toast.LENGTH_LONG).show()
                    return@setPositiveButton
                }
                if (pwd.isEmpty()) {
                    Toast.makeText(this, "密码不能为空", Toast.LENGTH_SHORT).show()
                    return@setPositiveButton
                }
                ServerStore(this).add(parsed, pwd)
                onServerChanged()
            }
            .setNeutralButton("扫码配对") { d, _ ->
                d.dismiss()
                openPairingScanner()
            }
            .setNegativeButton("取消", null)
            .show()
    }

    @Suppress("DEPRECATION")
    private fun openPairingScanner() {
        startActivityForResult(Intent(this, ScanActivity::class.java), REQ_SCAN)
    }

    /** 扫码后保存连接资料与设备 ID，启动标准的目录与桥接流程。 */
    private fun applyPairing(payload: String) {
        val pairing = ConfigParser.parsePairing(payload)
        if (pairing == null) {
            Toast.makeText(this, "配对码无效（缺密码或地址非法）", Toast.LENGTH_LONG).show()
            return
        }
        val store = ServerStore(this)
        if (pairing.personal) {
            if (!store.pair(pairing)) {
                Toast.makeText(this, "一个中继最多配对 32 台电脑", Toast.LENGTH_LONG).show()
                return
            }
        } else {
            store.add(pairing.server, pairing.secret, pairing.deviceId.orEmpty(), pairing.name)
        }
        val target = pairing.deviceId?.let { store.macCache().desktopNames()[it] }
            ?: ConfigParser.format(pairing.server)
        Toast.makeText(this, "正在连接 $target", Toast.LENGTH_SHORT).show()
        onServerChanged()
    }

    /** 服务器变化后重启连接（目录与桥接都建立在当前服务器上）。 */
    private fun onServerChanged() {
        prefs.edit().putBoolean(AudioStreamService.KEY_USER_STOPPED, false).apply()
        AudioStreamService.prepareRetry()
        AudioStreamService.instance?.reloadAfterSave() ?: maybeAutoStart(force = true)
        renderMacs()
        render()
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != REQ_SCAN || resultCode != RESULT_OK) return
        val payload = data?.getStringExtra(ScanActivity.EXTRA_PAYLOAD)
        if (payload.isNullOrBlank()) {
            Toast.makeText(this, "扫码结果为空", Toast.LENGTH_SHORT).show()
            return
        }
        applyPairing(payload)
    }

    // ---- 服务启停（自动连接） ----

    override fun onResume() {
        super.onResume()
        renderMacs()
        render()
        pollHandler.post(pollTask)
        maybeAutoStart()
    }

    override fun onPause() {
        super.onPause()
        pollHandler.removeCallbacks(pollTask)
        pttBtn.isPressed = false
        // PTT 兜底复位：息屏/来电/切走时 ACTION_UP 可能不送达，防止 pttHeld
        // 永久卡 true 导致持续推流（设计 §3.2 根因 B）
        AudioStreamService.instance?.setTalking(false)
    }

    /** 一键连接：未配置服务器不自动拉起；其余情况按用户开关自动连接。 */
    private fun maybeAutoStart(force: Boolean = false) {
        if (AudioStreamService.instance != null) return
        if (prefs.getBoolean(AudioStreamService.KEY_USER_STOPPED, false)) return
        if (!hasRelayPassword()) return
        if (!force && AudioStreamService.Status.state == StatusState.ERROR) return
        if (force) AudioStreamService.prepareRetry()
        requestPermissionsThenStart()
    }

    private fun requestPermissionsThenStart() {
        if (permissionRequestInFlight) return
        // 通知权限只影响状态栏可见性，不能阻断前台采音连接。
        val denied = listOf(Manifest.permission.RECORD_AUDIO).filter {
            checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED
        }
        if (denied.isEmpty()) {
            doStartService()
        } else {
            permissionRequestInFlight = true
            requestPermissions(denied.toTypedArray(), REQ_PERMS)
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != REQ_PERMS) return
        permissionRequestInFlight = false
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            doStartService()
        } else {
            AudioStreamService.Status.state = StatusState.ERROR
            AudioStreamService.Status.text = "错误：未授予麦克风权限，无法连接"
            Toast.makeText(this, R.string.err_no_mic_perm, Toast.LENGTH_LONG).show()
        }
    }

    private fun doStartService() {
        // 服务内部有 clientThread 存活检查，重复点击安全
        try {
            startForegroundService(Intent(this, AudioStreamService::class.java))
        } catch (_: RuntimeException) {
            AudioStreamService.Status.state = StatusState.ERROR
            AudioStreamService.Status.text = "错误：系统拒绝启动麦克风服务"
            Toast.makeText(this, "系统拒绝启动麦克风服务，请检查权限", Toast.LENGTH_LONG).show()
        }
    }

    private companion object {
        const val REQ_PERMS = 1
        const val REQ_SCAN = 2

        // V3.2 tokens（values/colors.xml 同源；代码内着色用）
        val COLOR_GREEN = 0xFF3FB950.toInt()
        val COLOR_BLUE = 0xFF58A6FF.toInt()
        val COLOR_AMBER = 0xFFF5B83D.toInt()
        val COLOR_RED = 0xFFF85149.toInt()
        val COLOR_GRAY = 0xFF3D444D.toInt()
        val COLOR_TX = 0xFFE6E9EE.toInt()
        val COLOR_TX2 = 0xFF8B949E.toInt()
    }
}
