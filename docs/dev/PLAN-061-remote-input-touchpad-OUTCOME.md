# PLAN-061 蓝图与蓝牙触摸板实施结果

2027-01-01 13:51（上海） · 基线 `efa2a2f8` · [计划](PLAN-061-remote-input-touchpad.md) · [系统蓝图](../design/remote-input-20270101-blueprint.md) · [用户说明](../../android-app/README.md#蓝牙触摸板)

## 交付

Android 0.3.0 (6) 调试版在「远程麦克风」首页增加[触摸板入口](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L108)。独立页面使用系统蓝牙 HID 外设服务。无需桌面安装和公网中继，包名、语音配对、v4、桌面与服务器实现保持原状。蓝图中的键盘、文本、统一设备关联和网络控制尚未实施。

- [页面与生命周期](../../android-app/app/src/main/java/com/remotevoice/app/TouchpadActivity.kt#L137) 处理权限、蓝牙开关、临时可见、已配对列表、失焦复位、旋转和退出。Android 8 保留语音能力。触摸板仅持久化速度和滚动方向。
- [连接与释放](../../android-app/app/src/main/java/com/remotevoice/app/HidMouse.kt#L52) 等待注册回调，注册 10 秒和发起连接 15 秒超时。[目标校验](../../android-app/app/src/main/java/com/remotevoice/app/PointerLink.kt#L13) 隔离已连接与用户已选中的设备，阻止自动接入直接获得输入。
- [触摸面](../../android-app/app/src/main/java/com/remotevoice/app/TouchSurface.kt#L45) 分派多指事件。[手势](../../android-app/app/src/main/java/com/remotevoice/app/PadInput.kt#L27) 使用 3 dp 防抖、250 ms 轻点上限、300 ms 和 32 dp 的连续点击范围。两指每 16 dp 一档滚轮。移动速度可调 0.5–4 倍，默认 2 倍。[报告](../../android-app/app/src/main/java/com/remotevoice/app/PadInput.kt#L135) 分为普通五字节和引导三字节。
- 复核修正了 Kotlin 按钮作用域内与 foreground 同名的变量、重复连接通知可能打断拖拽、失焦复位、临时可见提示过期、名称重复读取和点击无障碍路径。复查权限范围、旧版本入口、退出时先释放再注销、同名设备选择与迟到回调。蓝牙注册期间 Android 可能暂停外接键鼠接收服务，启用前已提示。

## 自动化与包校验

在 `android-app/` 执行以下命令。

```sh
./gradlew --offline --max-workers=3 :app:assembleDebug :app:testDebugUnitTest :app:lintDebug
```

- 构建成功。[11 项 JVM 测试](../../android-app/app/src/test/java/com/remotevoice/app/TouchpadTest.kt) 全部通过，覆盖单击双击、抬指换位、快速分段、低速精度、双指右击和滚动、第三指、取消、拖拽及按键、主机隔离、协议重置和分段失败。JUnit 仅参与测试。Lint 0 错误、51 条警告，涉及既有语音、扫码和资源等代码。未借此修改历史实现。
- Android 35 SDK、JDK 17。apksigner 验证 v2 通过。调试包在 `android-app/app/build/outputs/apk/debug/app-debug.apk` 并复制到 `~/Downloads/Remote-Voice-0.3.0-6-android-debug.apk`。最终包、下载目录副本与 Redmi 安装包 SHA-256 一致，均为 `f7b8975be11ad225c271417fac551e2e9005213dd9206daa0e66fb8dce57cedb`。不提交 APK。

## 双模拟器蓝牙联测

两台临时 Android 15 AOSP x86_64 模拟器经模拟蓝牙连接，接收端只用系统设置和输入驱动。手机端未配语音、未授予 RECORD_AUDIO。完成初测后删除临时实例，再用两台新实例及最终包复测首次配对、手势、后台释放和重新选择。截图为[竖屏](../ui-design/remote-input/touchpad.png)与[横屏](../ui-design/remote-input/touchpad-landscape.png)。

| 检查 | 实际结果 |
|---|---|
| 首次启用 | 拒绝权限进入应用设置提示。允许后注册成功。申请可见 120 秒，接收端系统发现手机，两端核对配对提示，手机端确认后显示绿色目标 |
| 主机识别 | 接收端 `adb -s emulator-5572 shell getevent -pl` 列出新增设备 event13，支持 BTN_MOUSE、BTN_RIGHT、REL_X、REL_Y、REL_HWHEEL 和 REL_WHEEL。复测要重新确认设备号 |
| 移动、按键与拖拽 | 接收端 `getevent -lt /dev/input/event13` 观察到位移和左右键 DOWN/UP，双击第二次保持期间有连续 REL_X，最后释放 |
| 双指 | 用模拟器控制台 `emu event send` 在发送端输入两个触点。默认竖轮 −5、横轮 +4，勾选反向后变为 +5、−4，双指轻点出现 BTN_RIGHT 按下及松开 |
| 横屏、切后台与断开 | 旋转后目标保持。按住左键并用另一指移动后回桌面，主机依次收到左键按下、X +52、Y −103、左键松开，接着鼠标设备消失 |
| 恢复 | 蓝牙关闭时可从系统对话框开启，已配对列表重新连接成功。关闭对端蓝牙后界面回到未开启状态，提示重新选择，重新连接后可再次使用 |
| 语音入口 | 返回原首页，未配对按住说话提示先扫码。未复测完整音频和 Fn 联动 |

## Redmi 注册问题与修复

经用户允许，核对已连接 Redmi（Android 13）中原包 0.2.2 (4) 的签名与本轮调试包一致，用 `adb install -r` 保留数据覆盖安装，无卸载或清空。用户自行确认附近设备权限。修复前，手机首次在 13:45:22.815 解绑，13:45:22.827 系统才登记回调，重试提示已有应用占用。

[Android 13 AOSP BluetoothHidDevice.java 第 553–588 行](https://android.googlesource.com/platform/packages/modules/Bluetooth/+/refs/heads/android13-release/framework/java/android/bluetooth/BluetoothHidDevice.java#553) 的注册方法读取服务结果后返回预存的默认值。修复前把这个值当成失败。按照[官方回调约定](https://developer.android.com/reference/android/bluetooth/BluetoothHidDevice)调整为[等待注册状态](../../android-app/app/src/main/java/com/remotevoice/app/HidMouse.kt#L65)，退出时即使仍在等待也请求注销。修正版覆盖后旧进程退出并解除占用。13:47:30.257 同步返回 false，13:47:30.260 回调 true，页面进入「连接电脑」并显示已配对列表。模拟器同步返回 true，回调也是 true。

未代用户配对或控制实体主机。退出再注册在模拟器完成，Redmi 验证到成功注册。Mac、Windows、Linux 物理蓝牙联测、滚动手感、长时间稳定性与端到端延迟仍待验证。可按[配对说明](../../android-app/README.md#蓝牙触摸板)用空白文档验证小目标点选、文字拖选、滚动和后台重连，再验证语音按住与切触摸板后的静音和 Fn 释放。突然物理断链无法保证最后一个松键报告送达。

## Linux 适配器检查

本机 `quant` 的 `/boot/config-$(uname -r)` 启用了蓝牙和 USB 蓝牙模块。检查时 `lsusb` 未见蓝牙控制器，现有 USB Receiver 仅有 03/01/02 鼠标接口。`lspci -nnk` 只见有线网卡，`rfkill list` 无设备，`/sys/class/bluetooth` 不存在，`bluetooth.service` 因目录条件不成立被跳过。可确认当前没有可用蓝牙适配器，无法仅凭这些结果排除固件中关闭的硬件。本机若不增加适配器，需要后续[局域网直连](../design/remote-input-20270101-blueprint.md#7-对本机-linux-的影响首期联测补充)。本轮未修改系统服务和硬件配置。
