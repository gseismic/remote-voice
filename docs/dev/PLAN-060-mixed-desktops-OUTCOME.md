# PLAN-060 混合桌面选机与传音结果

2027-01-01（上海） · 基于 `0c6aa8a7` · [实施计划](PLAN-060-mixed-desktops.md) · [使用说明](../../android-app/README.md)

## 实施与两轮审查

- [Android 显示名](../../android-app/app/src/main/java/com/remotevoice/app/DesktopNames.kt#L7) 在同一目录内按原名分组，含离线条目。无名或重名时显示末六位，仍重复则逐位延长。原始名称、完整 ID、v4 角色与字段名未改。电脑图标不区分平台。[两种扫码缓存](../../android-app/app/src/main/java/com/remotevoice/app/ServerStore.kt#L149) 在首份 LIST 前也能给出名称。桌面[配对弹窗](../../mac-app-tauri/web/app.js#L492) 仅用 d 字段的最后至多 12 位给用户核对，关闭时清空。若更长的相同尾号仍无法在桌面对照，给电脑设不同名称。
- [手机状态和操作](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L117) 统一扫码、占用、离线、点按、滑动和[通知](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L560) 的设备称呼。长名称在中间省略。手机只报告桥接与按住状态，动画不表示真实电平。帧总数覆盖本次服务的所有目标。
- 首轮发现已连接顺序和可见顺序不一致。滑动改用呈现过的就绪条目，点按和滑动共享[选机入口](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L417)。旧按钮和过期滑动不再选机。保存和扫码时[先清理旧会话](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L159)，再启动新会话，阻止旧回调覆盖新配对。选择和断开与按住操作同在主线程执行，并核对站点。
- 二审核对[显式切换和状态变更](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L416)、[长按断开](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L496)与[后台复位](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L581)。显式切换仍向旧目标请求释放，停止旧采集并向新目标同步按住状态。终止性错误会清除手势，暂时断线仍支持同机恢复。当前采音读取异常会停服并提示重试，已失效的采集线程不能停止新会话。补齐共享目录离线空名保留和同步启动失败的反馈。TALK 与 PCM 仍异步发送，切换前已在途的旧音频无法撤回。

## Linux 本地检查

- 在 `android-app/` 运行 `./gradlew --offline --max-workers=3 assembleDebug`。APK 包名为 `com.remotevoice.app`，版本为 0.2.3 (5)，通过 apksigner v2 校验。保留原扫码相机接口的弃用警告。未核对实体手机的安装签名。
- 用临时 JVM 检查程序直接调用本轮 Kotlin 编译出的 DesktopNames。8 项断言通过，覆盖普通同名的两台、用户自定义名、空名、未知 ID、独立目录复用 ID 和相同末六位的两台。未运行模拟器、真机或完整测试。此项没有覆盖实际目录持久化与网络切换。
- 在仓库根目录检查 `node --check mac-app-tauri/web/app.js` 与 `git diff --check`。在 Node 中对真实弹窗函数使用虚构载荷和模拟页面，核对个人与共享模式的尾号、提示和关闭清理。未调用真实凭据库或摄像头。运行 `scripts/build.sh linux --debug`，本轮只更新桌面配对提示，沿用内部版本 0.4.1。未安装、未部署，未改动手机或其他电脑。

Debian 构建成功，保留已有的 EventNotify.kind 未使用警告。已核对 amd64、主程序和桌面入口。以下两份调试包已在下载目录单独保存并通过 SHA-256 校验，未提交二进制文件。

| 本次产物 | SHA-256 |
| --- | --- |
| `Remote-Voice-0.2.3-5-android-debug.apk` | `ca435f688ea6101056ae266f33a90311fe55361eb0427dd98e6bb98c7fa31013` |
| `Remote-Voice-0.4.1-linux-amd64-debug.deb` | `cdd74da95febde4a571dd571ff5f6246be89341998b5a4c79ee394b3abe0fb1f` |

## 交给后续模型的真机验收

按[跨平台用例 T01、T02、T06、T07、T14](../design/desktop-20270101-cross-platform.md#112-关键用例)记录操作系统、应用包、驱动、实际录音输入、预期与结果。Windows 需先按[构建说明](../../mac-app-tauri/README.md#新平台构建和系统服务)在原生环境构建，另见[桌面待测项](PLAN-059-native-storage-build-OUTCOME.md#交给后续测试的范围)。

1. 在独立测试数据上，个人扫码和共享目录各做一轮。用 Mac、Linux、Windows 三台电脑，其中两台取相同名字。核对扫码提示、顶部状态、通知、离线恢复和重命名。切换站点后检查目标、缓存和凭据隔离。另验 0.2.2 兼容与同签名升级保留数据。
2. 按与目录不同的顺序连接三台电脑，三端各开实际录音。按住向 A 读标记甲，显式切 B 后读乙，切 C 后读丙，松手。分别回放，切换后新标记只能出现在新目标。反向滑动和点击各做一轮。手势中改变目录，确认不会跳到另一台电脑。
3. 按住时分别长按断开当前电脑、撤销等待目标、使配对失效、切到后台。其余电脑不能自动收到本次声音。短暂断网时分别保持按住和中途松开，恢复后只有第一种可向原目标继续传音。Mac 同时检查 Fn 已释放。
4. 实际会议软件验证输入，分别检查原生 Pulse 与 pipewire-pulse 晚开录音。持续 30 分钟间歇传音与切换，记录串音、延迟、资源增长和断开情况。不要附含二维码、凭据或私人语音的记录。
