package com.remotevoice.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.util.concurrent.atomic.AtomicInteger
import java.net.ServerSocket
import java.net.Socket
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLHandshakeException
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread

private class Refused(message: String) : IOException(message)

private fun sha256(bytes: ByteArray) = MessageDigest.getInstance("SHA-256")
    .digest(bytes).joinToString("") { "%02x".format(it) }

/** 扫码固定电脑的自签名叶证书。外层中继始终另走系统 CA 和 HTTPS 主机名校验。 */
private class PadTrust(private val pin: String) : X509TrustManager {
    override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
    override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) {
        throw CertificateException("不支持客户端证书")
    }
    override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
        val leaf = chain?.firstOrNull() ?: throw CertificateException("缺少证书")
        leaf.checkValidity()
        if (sha256(leaf.encoded) != pin) throw CertificateException("电脑身份已更换")
    }
}

/** 每次尝试建立独立 TLS 流、发送队列和取消域。UI 回调只对当前对象有效。 */
internal class NetworkMouse(
    val route: PadRoute,
    private val target: PadTarget,
    private val ready: (NetworkMouse) -> Unit,
    private val failed: (NetworkMouse, String, Boolean) -> Unit,
    private val picture: (NetworkMouse, Int, Bitmap?, String?) -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private val finished = AtomicBoolean()
    private val sockets = mutableListOf<Socket>()
    private val unconfirmed = AtomicInteger()
    private val queue = ArrayBlockingQueue<PadPacket>(64)
    private val timeout = Runnable { finish("连接超时", true) }
    @Volatile private var active = false

    private fun track(socket: Socket): Socket {
        synchronized(sockets) {
            if (finished.get()) {
                socket.close()
                throw IOException("连接已停止")
            }
            sockets.add(socket)
        }
        socket.tcpNoDelay = true
        socket.soTimeout = 5000
        return socket
    }

    fun start() {
        main.postDelayed(timeout, if (route == PadRoute.LAN) 4300 else 12000)
        thread(isDaemon = true, name = "pointer-connect") {
            try {
                val raw = if (route == PadRoute.LAN) {
                    track(Socket()).apply { connect(InetSocketAddress(target.address!!, 39761), 1800) }
                } else relay()
                val ctx = SSLContext.getInstance("TLS")
                ctx.init(null, arrayOf(PadTrust(target.pin)), null)
                val tls = ctx.socketFactory.createSocket(raw, "remote-input", raw.port, true) as SSLSocket
                tls.soTimeout = 4000
                tls.startHandshake()
                val output = DataOutputStream(tls.outputStream)
                val input = DataInputStream(tls.inputStream)
                output.writeBytes("RIP1" + target.token)
                output.flush()
                when (input.readUnsignedShort()) {
                    0x4f4b -> Unit
                    0x4259 -> throw Refused("电脑正在使用或已停止接收")
                    else -> throw Refused("配对无效，请重新扫码")
                }
                if (finished.get()) return@thread
                active = true
                main.removeCallbacks(timeout)
                main.post { if (!finished.get()) ready(this) }
                thread(isDaemon = true, name = "pointer-send") { writeLoop(output) }
                tls.soTimeout = 2900
                while (!finished.get()) {
                    when (val kind = input.read()) {
                        46 -> unconfirmed.decrementAndGet()
                        33 -> throw Refused("电脑已停止接收")
                        'J'.code, 'D'.code, 'E'.code -> readPicture(kind, input)
                        else -> throw IOException("连接已断开")
                    }
                }
            } catch (e: Refused) {
                finish(e.message.orEmpty(), false)
            } catch (_: SSLHandshakeException) {
                finish("无法核验连接身份，请确认目标和配对码", false)
            } catch (_: Exception) {
                finish(if (active) "连接已中断" else "无法连接，请检查电脑接收开关和网络", true)
            }
        }
    }

    /** 解码在网络线程进行。先验证尺寸，再分配像素缓冲。 */
    private fun readPicture(kind: Int, input: DataInputStream) {
        val serial = input.readUnsignedShort()
        val error = when (kind) {
            'D'.code -> "电脑尚未允许投屏。请先停止接收，勾选「允许投屏至手机」，再开启接收并重新连接。"
            'E'.code -> "无法读取电脑画面，请检查桌面状态后重新投屏。"
            else -> null
        }
        val bitmap = if (error == null) {
            val length = input.readInt()
            if (length !in 1..1048576) throw Refused("投屏帧长度无效")
            val jpeg = ByteArray(length).also { input.readFully(it) }
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(jpeg, 0, length, bounds)
            if (bounds.outMimeType != "image/jpeg" || bounds.outWidth !in 1..1440 || bounds.outHeight !in 1..1080) {
                throw Refused("投屏画面尺寸无效")
            }
            BitmapFactory.decodeByteArray(jpeg, 0, length) ?: throw Refused("投屏画面解码失败")
        } else null
        main.post { if (!finished.get()) picture(this, serial, bitmap, error) }
    }

    fun send(event: MouseReport) = send(PadPacket.relative(event))

    fun send(event: PadPacket) {
        if (active && !finished.get() && !queue.offer(event)) finish("网络拥塞，已停止本次操作", false)
    }

    private fun writeLoop(output: DataOutputStream) {
        var idle = PadPacket(0)
        try {
            while (!finished.get()) {
                val event = queue.poll(400, TimeUnit.MILLISECONDS) ?: idle
                if (finished.get()) return
                if (unconfirmed.incrementAndGet() > 96) {
                    finish("网络积压，已停止本次操作", false)
                    return
                }
                idle = event.heartbeat()
                output.write(event.bytes())
                output.flush()
            }
        } catch (_: Exception) {
            finish("发送中断", true)
        }
    }

    fun close() = finish(null, false)

    private fun finish(message: String?, retry: Boolean) {
        if (!finished.compareAndSet(false, true)) return
        main.removeCallbacks(timeout)
        active = false
        queue.clear()
        thread(isDaemon = true, name = "pointer-close") {
            synchronized(sockets) { sockets.forEach { runCatching { it.close() } } }
        }
        if (message != null) main.post { failed(this, message, retry) }
    }

    private fun writeFrame(out: DataOutputStream, type: Int, data: ByteArray) = synchronized(out) {
        out.writeByte(type)
        out.writeInt(data.size)
        out.write(data)
        out.flush()
    }

    private fun readFrame(input: DataInputStream): Pair<Int, ByteArray> {
        val type = input.readUnsignedByte()
        val length = input.readInt()
        if (length !in 0..65536) throw Refused("中继返回的帧长度无效")
        return type to ByteArray(length).also { input.readFully(it) }
    }

    private fun relay(): Socket {
        val host = AudioStreamService.DEFAULT_SERVER.removePrefix("https://")
        val raw = track(Socket())
        raw.connect(InetSocketAddress(host, 443), 4000)
        val tls = (SSLSocketFactory.getDefault() as SSLSocketFactory)
            .createSocket(raw, host, 443, true) as SSLSocket
        tls.sslParameters = tls.sslParameters.apply { endpointIdentificationAlgorithm = "HTTPS" }
        tls.startHandshake()
        val input = DataInputStream(tls.inputStream)
        val output = DataOutputStream(tls.outputStream)
        upgradeRelayHttps(host, 443, input, output)
        val auth = JSONObject().put("proto", 4).put("role", "paired-phone")
            .put("secret", sha256(target.token.toByteArray())).put("target", "pair-" + target.id)
        writeFrame(output, 1, auth.toString().toByteArray())
        val (type, body) = readFrame(input)
        if (type != 2) {
            when (body.toString(Charsets.UTF_8)) {
                "invalid-target" -> throw IOException("目标离线")
                "peer-busy" -> throw Refused("电脑已被其他手机占用")
                else -> throw Refused("中继拒绝连接，请检查配对或稍后重试")
            }
        }
        val (state, online) = readFrame(input)
        if (state != 7 || online.singleOrNull()?.toInt() != 1) throw IOException("未建桥")
        // 为系统 SSLSocket 提供双向字节流。限定回环，并核对本进程刚建立的两个端口。
        val loop = InetAddress.getByName("127.0.0.1")
        val client = track(Socket())
        val pipe = ServerSocket(0, 1, loop).use { server ->
            server.soTimeout = 1000
            client.connect(InetSocketAddress(loop, server.localPort), 1000)
            track(server.accept()).also {
                if (it.port != client.localPort || it.inetAddress != loop) throw Refused("本机通道异常")
            }
        }
        pipe.soTimeout = 0
        tls.soTimeout = 8000
        tunnel {
            val buffer = ByteArray(16384)
            val source = pipe.getInputStream()
            while (!finished.get()) {
                val n = source.read(buffer)
                if (n <= 0) break
                writeFrame(output, 4, buffer.copyOf(n))
            }
        }
        tunnel {
            val dest = pipe.getOutputStream()
            while (!finished.get()) {
                val (kind, data) = readFrame(input)
                when (kind) {
                    4 -> dest.write(data)
                    5 -> writeFrame(output, 6, byteArrayOf())
                    7 -> if (data.singleOrNull()?.toInt() != 1) {
                        // 先让 TLS 读取线程处理已到达的结束标记，防止误判为可重试断线。
                        pipe.shutdownOutput()
                        return@tunnel
                    }
                }
            }
        }
        return client
    }

    private fun tunnel(pump: () -> Unit) {
        thread(isDaemon = true, name = "pointer-relay") {
            try {
                pump()
            } catch (_: IOException) {
                finish("服务器连接中断", true)
            }
        }
    }
}
