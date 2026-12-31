# 公网中继迁移代码审查

基线 `fc4dbccc`，2027-01-01 05:38（上海）。范围为 Nginx、Go 中继、Mac 和 Android 地址、扫码和登记链路。行号取自基线，可用 `git show fc4dbccc:相对路径 | nl -ba` 复核。

## 影响上线的问题

1. **高，域名和证书必须同时切换。** `deploy/voice.gpt60.com/nginx.conf:4,13,21-24` 把虚拟主机、跳转和证书都指向旧站，`reload-nginx.sh:5` 也只响应旧证书续期。直接复制会造成新域名无法匹配。已准备独立的 [新站](../../deploy/voice-lz.github.ren/README.md)，保留 HTTP/1.1 Upgrade。初始域名预检返回 NXDOMAIN，用户更正后的 voice-lz.github.ren 已解析到目标机。
2. **高，健康检查通过不代表能配对。** `server/internal/server/http_relay.go:15-19,56` 的健康接口独立于认证，HTTPS 禁止自助登记。`device_registry.go:46-49,78-88` 允许缺文件启动，`server.go:324-330` 拒绝未设密码的手机登录。旧部署说明第 36、44–47 行在重建时会递归改属主、直接截断目标文件，传输失败可能丢登记。已修正文档。迁移需核实源文件并校验，空库需通过回环登记。
3. **中，已保存的客户端地址不会更新。** `android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt:740` 是默认值，`ServerStore.kt:94-114,174-177` 按地址、端口和传输模式保存。Mac 的 `mac-app-tauri/web/index.html:152` 仅为提示，`mac-app-tauri/src-tauri/src/controller.rs:375-403,476-498` 根据实际配置生成二维码。已改默认值和提示。切换时先改 Mac，再扫码，保留旧地址以便回退。
4. **中，Android 手改地址时空密码可能沿用错误条目。** `android-app/app/src/main/java/com/remotevoice/app/SettingsActivity.kt:92-96` 取当前激活项密码，`ServerStore.kt:98-107` 会覆盖目标条目密码。若 A、B 两个中继密码不同，从 A 将地址改为 B 并留空密码，B 的原密码会被 A 的值覆盖。此次保留已有设置行为。建议后续仅对同一地址保留密码，跨中继时读取目标条目或要求显式输入。迁移使用扫码路径 `MainActivity.kt:501-514`。
5. **中，Go 桥接测试偶发误报。** `server/internal/server/server_test.go:125-135,179,571,597` 写完登记帧就允许手机在另一连接认证。修复前断线重连测试 50 次失败 5 次。利用 `session.go:59-87` 同一连接串行分发，把 HTTP 测试的 PING/PONG 等待提取到登记助手。修复后断线重连、热更、HTTPS 桥接各 50 次通过，未改线上协议。
6. **低，Mac 测试包含无效断言。** `mac-app-tauri/src-tauri/src/relay.rs:1357` 对无符号帧数判断大于等于零总为真。该测试脚本只发 TALK，因此仍能验证自签回落和说话事件，不能用这行证明收到了音频。独立音频用例另测，未扩大本次改动范围。

部署实测见 [PLAN-050 结果](PLAN-050-relay-domain-OUTCOME.md)。
