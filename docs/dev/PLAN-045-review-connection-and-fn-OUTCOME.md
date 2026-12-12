# PLAN-045 连接恢复、语音目标与 Fn 状态修复结果

2026-12-13（上海），基线 `6b82f47d`，对应 [实施计划](PLAN-045-review-connection-and-fn.md)。本轮复核了 `d08e38d..6b82f47` 的九条评审意见及相关状态切换。

## 逐项复核

| 优先级与场景 | 改动与验证 |
| --- | --- |
| P1 Mac 直接重连 | [app.js](../../mac-app-tauri/web/app.js#L469) 统一从后端状态回填，编辑时暂停，关闭或取消后恢复。WKWebView 加载构建产物并模拟 Tauri 调用。以已保存的 `false/double` 启动，从底部按钮断开再连接、编辑时收到统计刷新后取消并从状态栏重连，两次截获的 `save_settings` 都是 `false/double`，显式保存能改为 `true/hold`。 |
| P1 目标失效 | [AudioStreamService.kt](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L419) 仅移除新 LIST 中消失的等待桥接，撤销当前选择时清除按住状态。A、B 均已就绪，按住向 A 发送，令 A 离线再从目录移除。保存目标变空，B 保留原连接，在重新选中并重新按下前未收到音频或 TALK-on。主动断开当前桥接时，按住期间同样不会转交手势。 |
| P1 TOFU 首次信任 | [RelayClient.kt](../../android-app/app/src/main/java/com/remotevoice/app/RelayClient.kt#L236) 每次非标准验证握手都在 AUTH 前调用 [TrustStore.kt](../../android-app/app/src/main/java/com/remotevoice/app/TrustStore.kt#L29)，按主机及端口串行核对并同步保存首条记录。重启应用后两条连接拒绝新证书且未发送 AUTH，显式确认才写入新指纹。并发首次握手分别提供两张证书，只有匹配所存指纹的一条发送了 AUTH。单独登录时 AUTO 自签回落保存指纹，STRICT 遇到自签证书不回落、不写入。 |
| P2 手动放下 Fn | [controller.rs](../../mac-app-tauri/src-tauri/src/controller.rs#L527) 保留手机 TALK，由 [keyinject.rs](../../mac-app-tauri/src-tauri/src/keyinject.rs#L76) 提供本地按住状态。[回归测试](../../mac-app-tauri/src-tauri/src/controller.rs#L1001) 验证手动释放后菜单仍显示正在说话，重复按下不再触发，松开只处理一次，下一轮按下可以恢复。双击模式也保留结束事件。 |
| P2 忙碌缓存 | [MainActivity.kt](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L302) 仅用本次登录收到的目录标记在线及占用，点击时重新核对。[目录处理](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L231) 与[建桥回调](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L401) 排除本机占用。其他会话占用的条目不发起认证，停服后可从缓存点选刚断开的 Mac。 |
| P2 重试与停止 | [MainActivity.kt](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L425) 共用重试判断，在等待重试时提供独立的「停止服务」。只断目录后单击恢复不替换原桥接，点停止会断开全部连接并保留手动停服标记。 |
| P2 状态一致性 | [MainActivity.kt](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L195) 区分目录失联、目标断开、服务已停和证书待确认。关闭自动重连后切断当前桥接，顶部和中央都提示已断开及重试方式。仅目录失联时保留可用桥接的状态与计时。 |
| P2 Fn 按钮 | [app.js](../../mac-app-tauri/web/app.js#L211) 与 [styles.css](../../mac-app-tauri/web/styles.css#L219) 只在有权限且实际保持按键时显示操作。WKWebView 实测未授权时计算样式为 `display: none` 且宽度为 0。授权并按住时可见，手动释放后隐藏，仍显示对端说话中。 |
| P3 重连计时 | [AudioStreamService.kt](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L503) 同步按住、桥接和计时状态。对同一 Mac 连续按住，断桥后自动重新建桥，两次均收到 TALK-on，计时恢复，重复就绪不重置。 |

## 验证环境与证据

- Android Studio JBR 17、Android SDK 35，在 `android-app/` 执行 `./gradlew --offline --max-workers=3 assembleDebug lintDebug` 通过。初次离线构建缺 Kotlin 缓存，联网补齐后复跑。lint 为 0 错误、56 警告，含自定义信任管理器、方向锁定、触控可访问性和文案等。对 `app/build/outputs/apk/debug/app-debug.apk` 执行 `apksigner verify --verbose` 通过 v2 签名，SHA-256 为 `69728bde12b14775e414299afc7e246e8d8fb28d6fa41c4bae9a0ac0fa207fdd`。
- 只读 Android 35 模拟器通过 `adb reverse` 连接临时本地 TLS 测试中继，使用两张自签证书和 v4 的 AUTH、LIST、PEER_STATE、TALK、AUDIO 帧。按连接记录认证目标、控制帧和音频帧数，通过应用私有测试配置核对选中 ID 和指纹。动态界面有时无法导出视图树，末轮直接比对截图及中继记录。末版 APK 的一次按住跨两次连接，恢复后计时为 `00:11`，松手后为 `00:00`。随后 A 传输 16 帧后失效，测试中继收到的 B 累计帧数保持 391，明确选择并按下后才增加到 417。
- Mac 在 `mac-app-tauri/` 执行 `node --check web/app.js`、`pnpm run build`，在 `src-tauri/` 执行 `cargo test --locked --offline --release` 通过 31 项。全量 `cargo fmt --check` 报告未改动的 `src/config.rs` 和 `src/relay.rs` 存在格式差异。本次改动的 `src/controller.rs`、`src/keyinject.rs` 通过 `rustfmt --check --edition 2021`。WKWebView 使用真实前端构建产物，模拟桌面命令返回与事件回调。
- 在 `server/` 直接运行 `go test -race ./... -count=1` 会扫描到未纳入 Git 的本地 `data/plan-031/blackhole-meter.c` 并报错。保留原数据，在 `git archive HEAD server` 导出的跟踪源码执行全量竞态测试及 `go vet ./...` 通过。工作区中另跑 `go test -race -count=1 . ./cmd/... ./internal/...` 与对应 `go vet` 通过。
- 本轮只验证客户端代码、模拟器与本地测试中继，未在正式设备安装、切换公网证书或进行真机听写和 BlackHole 音质验收。

## 复审与复测

首轮联调发现停服、证书变更和目录失联时有提示冲突。再次复查时，发现同一登录会话内刚断开的 Mac 可能被本机留下的占用标记拦住，Android 35 的系统栏还会遮挡顶部操作。修复后在末版 APK 暂停发送新 LIST，断开当前桥接，点选该 Mac 即可重新建桥，其他会话占用的 Mac 仍显示忙碌。截图确认停止按钮位于系统栏下方，断桥后顶部和中央均显示「连接已断开」。证书变化时，视图树显示「服务器证书已更换 · 请确认」和「重新信任并重连」，确认后才收到两条新认证。

05:14 的一次模拟器启动测试中，登录和桥接均已认证，测试端未等到首条 TALK。Android 记录了 MainActivity 等待窗口焦点事件 5061 毫秒的 ANR。当时模拟器 CPU 压力较高，缺少可定位到代码的主线程调用栈，原因未确定。用同一 APK 单独复测时按当前连接的首次 TALK 判断就绪，并延长测试等待时间。重试、停止、占用与证书确认场景均通过，未再次出现 ANR。此项仍应在真机冷启动时留意。

末轮重新检查九项评审场景及相邻路径，包括旧回调失效、按住和松开时序、并发证书核对、目录有效期、弹窗取消以及 Fn 按键释放。未发现还需修改的相关逻辑，末轮没有再改代码。
