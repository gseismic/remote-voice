# PLAN-061 Remote Input 蓝图与蓝牙触摸板

2027-01-01 13:30（上海） · 基线 `efa2a2f8` · [系统设计](../design/remote-input-20270101-blueprint.md)

## 目标和依据

手机补齐电脑缺少的输入设备。本轮先规划麦克风、触摸板、键盘与目标、传输的关系，再交付前台 Android 蓝牙触摸板。保留 [现有语音操作](../../android-app/README.md)、包名、配对数据和 [v4 协议](../../server/internal/protocol/protocol.go#L16)。不扩展服务器或桌面控制权限，不实现键盘或网络指针。开发版从 0.2.3 (5) 升至 0.3.0 (6)。

## 步骤

1. 记录交互和传输备选、能力矩阵、目标与授权、事件契约、演进阶段、失败恢复、验收与两轮复核。区分本次承诺与远期构想。
2. 增加独立前台触摸板页面。API 26–27 留在语音路径并说明限制。按需获取蓝牙权限，支持系统开启蓝牙、临时可见及已配对列表。只向本次明确选定且已连接的主机发送，主动停止和失效时释放。
3. 实现平台无关手势与鼠标报告，单指相对移动、单击/双击、双指右击和纵横滚动、双击拖动、独立左右键、速度和滚动方向。接入 Android HID Device，区分普通与引导模式，防止取消、掉线和迟到回调跨设备发送。
4. 增加可重复 JVM 测试。核对输入、报文、目标隔离与重置路径。调试构建、Lint、签名、模拟器界面与蓝牙验证，能建立虚拟对端时检查实际接收事件。未经允许不覆盖实体手机或连接私人主机。记录实测边界与待验事项。
5. 更新使用和排障文档，复查实现，修复后回归，写结果及索引。仅暂存本轮文件，中文提交并立即推送。

## 验收与回退

- 语音未配对时也能进入，触摸板不依赖麦克风权限或公网；进入即停止按住说话。蓝牙不可用时可返回语音。连接前和切换后手势不得泄露。
- HID 主机看到鼠标，输入与按钮状态匹配。中止时尽力发全释放，已经物理断链则清空本地状态且不重放。无未经确认的设备切换。新增权限无扫描、定位。
- 基线 `cd android-app && ./gradlew --offline --max-workers=3 :app:testDebugUnitTest :app:assembleDebug` 成功，测试任务 NO-SOURCE。若新功能出现兼容问题，退出触摸板或回退本提交重新构建，保留原数据。
- 结果文件为 [PLAN-061-remote-input-touchpad-OUTCOME.md](PLAN-061-remote-input-touchpad-OUTCOME.md)。

## 实施前自查

1. 语音中继和系统蓝牙的身份、授权不等价，不能按同名自动绑定。中继协议、语音选机手势、采音服务不承担鼠标转发。
2. 手机存在 HID 服务不代表可注册。检查异步回调、拒绝授权、接收端先连接、前后台切换和未收到抬起。保留老系统安装能力，将 HID API 隔离到 28 以上。

## 真机复核后调整（13:46）

Redmi 授权后，第一包 13:45:22 的蓝牙代理在系统完成注册前就解绑，重试出现占用提示。按 [Android 注册回调契约](https://developer.android.com/reference/android/bluetooth/BluetoothHidDevice#registerApp(android.bluetooth.BluetoothHidDeviceAppSdpSettings,%20android.bluetooth.BluetoothHidDeviceAppQosSettings,%20android.bluetooth.BluetoothHidDeviceAppQosSettings,%20java.util.concurrent.Executor,%20android.bluetooth.BluetoothHidDevice.Callback))，同步返回值不代表注册状态。增加无设备标识的注册结果记录，移除据此提前解绑的分支。只认回调及超时，复测同签名修正版在 Redmi 上的注册和退出再启用，依然不代用户确认系统授权或配对。最终交付包和哈希以复测结果为准。

## 路径优先级补充（13:49）

结合当前 Linux 主机无可用蓝牙控制器的检查和用户提出的优先级，蓝图细化同一目标下蓝牙、局域网、公网的选择、回退和恢复。首期代码范围仍为蓝牙触摸板。
