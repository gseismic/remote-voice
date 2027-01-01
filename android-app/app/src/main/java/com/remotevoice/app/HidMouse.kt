package com.remotevoice.app

import android.annotation.SuppressLint
import android.annotation.TargetApi
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothHidDevice
import android.bluetooth.BluetoothHidDeviceAppSdpSettings
import android.bluetooth.BluetoothProfile
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import java.util.concurrent.Executor

/** 一次前台注册使用一个对象。页面已检查权限，仍要处理运行中撤权和服务失效。 */
@TargetApi(28)
@SuppressLint("MissingPermission")
internal class HidMouse(
    private val adapter: BluetoothAdapter,
    private val changed: () -> Unit,
    private val failed: (String) -> Unit,
) : BluetoothProfile.ServiceListener {
    private val main = Handler(Looper.getMainLooper())
    private val link = PointerLink<BluetoothDevice> { device, bytes ->
        proxy?.sendReport(device, 0, bytes) == true
    }
    private var proxy: BluetoothHidDevice? = null
    private var closed = false
    private var registered = false
    private val timeout = Runnable {
        if (!closed) fail(if (registered) "连接超时，请确认电脑已开启蓝牙，再重试。"
        else "未能注册蓝牙鼠标，请检查手机支持情况或关闭其他蓝牙键鼠应用。")
    }

    val ready get() = registered && !closed
    val active get() = link.active
    val incoming get() = link.connected?.takeIf { active == null }
    val pending get() = link.selected?.takeIf { active == null }

    private inline fun guarded(action: () -> Unit) {
        if (closed) return
        try {
            action()
        } catch (_: SecurityException) {
            fail("附近设备权限不可用，请在应用设置中允许后重试。")
        } catch (_: RuntimeException) {
            fail("蓝牙服务不可用，请检查蓝牙后重试。")
        }
    }

    fun open(context: Context) = guarded {
        main.postDelayed(timeout, 10000)
        if (!adapter.getProfileProxy(context.applicationContext, this, BluetoothProfile.HID_DEVICE)) {
            fail("手机不支持蓝牙鼠标，或服务尚未就绪。")
        }
    }

    override fun onServiceConnected(profile: Int, service: BluetoothProfile) {
        if (closed || proxy != null || service !is BluetoothHidDevice) {
            runCatching { adapter.closeProfileProxy(profile, service) }
            return
        }
        proxy = service
        guarded {
            val sdp = BluetoothHidDeviceAppSdpSettings(
                "Remote Input", "Bluetooth Mouse", "Remote Voice",
                BluetoothHidDevice.SUBCLASS1_MOUSE, MouseReport.descriptor,
            )
            // Redmi Android 13 可在同步返回 false 后完成注册。只按回调和超时结束等待。
            val result = service.registerApp(sdp, null, null, Executor { main.post(it) }, callback)
            Log.i("RemoteInput", "蓝牙鼠标注册请求返回 $result，等待系统回调")
        }
    }

    override fun onServiceDisconnected(profile: Int) {
        if (!closed) fail("蓝牙服务已断开，请重新开启触摸板。")
    }

    fun select(device: BluetoothDevice) = guarded {
        if (!ready || device.bondState != BluetoothDevice.BOND_BONDED) {
            fail("设备还未配对，请先在系统中完成配对。")
            return
        }
        if (!link.select(device)) return
        if (proxy?.getConnectionState(device) == BluetoothProfile.STATE_CONNECTED) {
            connected(device)
        } else {
            main.postDelayed(timeout, 15000)
            if (proxy?.connect(device) != true) {
                fail("无法连接，请从电脑的蓝牙设置连接本机后重试。")
            } else changed()
        }
    }

    private fun connected(device: BluetoothDevice) {
        if (!link.joined(device)) {
            proxy?.disconnect(device)
            return
        }
        if (active != null) {
            main.removeCallbacks(timeout)
            if (!link.send(MouseReport(0))) {
                fail("电脑未接受鼠标报告，请重新连接。")
                return
            }
        }
        changed()
    }

    fun send(event: MouseReport) = guarded {
        if (ready && !link.send(event)) fail("鼠标发送失败，已停止控制。请重新连接。")
    }

    private val callback = object : BluetoothHidDevice.Callback() {
        override fun onAppStatusChanged(pluggedDevice: BluetoothDevice?, registered: Boolean) = guarded {
            Log.i("RemoteInput", "蓝牙鼠标注册回调 $registered")
            if (!registered) {
                fail("蓝牙鼠标注册已失效，请保持页面在前台后重试。")
                return
            }
            if (ready) return
            this@HidMouse.registered = true
            main.removeCallbacks(timeout)
            // pluggedDevice 可能只是上次绑定过的主机，不能据此开始控制。
            val hosts = proxy?.connectedDevices.orEmpty()
            if (hosts.isEmpty()) changed() else hosts.forEach { connected(it) }
        }

        override fun onConnectionStateChanged(device: BluetoothDevice, state: Int) = guarded {
            when (state) {
                BluetoothProfile.STATE_CONNECTED -> if (ready && link.connected != device) connected(device)
                BluetoothProfile.STATE_DISCONNECTED,
                BluetoothProfile.STATE_DISCONNECTING -> {
                    if (device == link.connected || device == link.selected) {
                        fail("蓝牙连接已断开，请重新选择电脑。")
                    }
                }
            }
        }

        override fun onVirtualCableUnplug(device: BluetoothDevice) = guarded {
            if (device == link.connected || device == link.selected) fail("电脑已移除鼠标，请重新配对。")
        }

        override fun onSetProtocol(device: BluetoothDevice, protocol: Byte) = guarded {
            link.protocol(device, protocol == BluetoothHidDevice.PROTOCOL_BOOT_MODE)
        }

        override fun onGetReport(device: BluetoothDevice, type: Byte, id: Byte, bufferSize: Int) = guarded {
            if (type != BluetoothHidDevice.REPORT_TYPE_INPUT || id.toInt() != 0) {
                proxy?.reportError(device, BluetoothHidDevice.ERROR_RSP_INVALID_RPT_ID)
            } else {
                val data = link.snapshot(device)
                val size = if (bufferSize in 1 until data.size) bufferSize else data.size
                proxy?.replyReport(device, type, id, data.copyOf(size))
            }
        }

        override fun onSetReport(device: BluetoothDevice, type: Byte, id: Byte, data: ByteArray) = guarded {
            proxy?.reportError(device, BluetoothHidDevice.ERROR_RSP_UNSUPPORTED_REQ)
        }
    }

    private fun fail(message: String) {
        close()
        failed(message)
    }

    fun close() {
        if (closed) return
        closed = true
        main.removeCallbacks(timeout)
        val device = link.connected ?: link.selected
        runCatching { link.clear() }
        val service = proxy ?: return
        if (device != null) runCatching { service.disconnect(device) }
        // 关闭时可能仍在等待注册回调，主动请求撤销本应用的注册。
        runCatching { service.unregisterApp() }
        runCatching { adapter.closeProfileProxy(BluetoothProfile.HID_DEVICE, service) }
        proxy = null
    }
}
