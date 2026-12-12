package com.remotevoice.app

import android.content.SharedPreferences
import java.util.Locale

/**
 * Android 端内部 TOFU 仓库。
 * 指纹按 server 地址隔离，用户切换服务器时不会把旧服务器的证书带过去。
 */
object TrustStore {

    private const val KEY_FINGERPRINTS = "fingerprints"

    fun serverKey(host: String, port: Int): String =
        "${host.trim().lowercase(Locale.ROOT)}:$port"

    fun load(prefs: SharedPreferences, serverKey: String): String {
        val records = try {
            org.json.JSONObject(prefs.getString(KEY_FINGERPRINTS, "{}") ?: "{}")
        } catch (_: org.json.JSONException) {
            return ""
        }
        val value = records.optString(serverKey, "")
        return normalize(value).takeIf(::isValid) ?: ""
    }

    /** 登录和桥接可能同时首次握手。网络线程在 AUTH 前串行比对并落盘，已有记录不能被覆盖。 */
    @Synchronized
    fun verifyOrRemember(prefs: SharedPreferences, serverKey: String, fingerprint: String): Boolean {
        val value = normalize(fingerprint)
        require(isValid(value))
        val records = try {
            org.json.JSONObject(prefs.getString(KEY_FINGERPRINTS, "{}") ?: "{}")
        } catch (e: org.json.JSONException) {
            throw java.io.IOException("无法读取服务器证书记录", e)
        }
        if (records.has(serverKey)) return normalize(records.optString(serverKey)) == value
        records.put(serverKey, value)
        if (!prefs.edit().putString(KEY_FINGERPRINTS, records.toString()).commit()) {
            // commit 失败时内存中的值仍可能已更新，不能让下一条连接误以为已经落盘。
            clear(prefs, serverKey)
            throw java.io.IOException("无法保存服务器证书记录")
        }
        return true
    }

    /** 用户主动清除某服务器的信任记录；下次连接重新 TOFU。 */
    @Synchronized
    fun clear(prefs: SharedPreferences, serverKey: String) {
        val records = try {
            org.json.JSONObject(prefs.getString(KEY_FINGERPRINTS, "{}") ?: "{}")
        } catch (_: org.json.JSONException) {
            return
        }
        records.remove(serverKey)
        prefs.edit().putString(KEY_FINGERPRINTS, records.toString()).apply()
    }

    private fun normalize(value: String): String =
        value.filter { !it.isWhitespace() && it != ':' && it != '-' }
            .lowercase(Locale.ROOT)

    private fun isValid(value: String): Boolean =
        value.length == 64 && value.all { it in '0'..'9' || it in 'a'..'f' }
}
