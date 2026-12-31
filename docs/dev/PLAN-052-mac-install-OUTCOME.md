# PLAN-052 实体 Mac 安装结果

[实施计划](PLAN-052-mac-install.md) · [安装包来源与校验和](PLAN-051-pair-mac-OUTCOME.md)

2027-01-01 06:30（上海），在用户指定的 Intel Mac（macOS 12.7.6）更新了 `/Applications/Remote Voice.app`，0.4.0 → 0.4.1。

- 传输前后 ZIP SHA-256 与 PLAN-051 一致。核对标识 `com.remotevoice.mac`、版本、x86_64 与 arm64 两个切片。安装前后 codesign 严格验证通过，临时签名，未经 Apple 公证。安装后主程序与 ZIP 内文件逐字节相同。
- 正常退出旧版，独立替换应用包。备份保存在当前用户的 `~/Library/Application Support/Remote Voice Backups/upgrade-041.*/`，包含已核验的旧版压缩包、旧版目录和配置文件副本。配置信息未提交。
- 旧设置使用迁移早期的 `https://voice.github.ren`，不在 [默认迁移范围](../../mac-app-tauri/src-tauri/src/config.rs) 内。在该 Mac 上精确替换成 `https://voice-lz.github.ren`。对比配置只有 server 改变，权限仍为 0600。自动重连开启，用户尚未允许本机远程语音。
- 通过当前图形会话启动新版，复核单实例、启动完成和主窗口可见。Mac 请求新站 /healthz 返回 200，TLS 校验通过。系统音频设备列表中有 BlackHole 2ch。未代用户点击允许或授予辅助功能权限，未读取二维码，实体机扫码、传声和 Fn 尚未验证。
