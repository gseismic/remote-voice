# PLAN-064 横竖屏与投屏画板实施结果

2027-01-01 15:40（上海） · 基线 `63f17edb` · [计划](PLAN-064-mirror.md) · [设计](../design/touchpad-20270101-mirror.md) · [操作说明](../../android-app/README.md#投屏画板)

## 交付

Android 0.3.2 (8) 与 Linux X11 接收器已安装。触摸板支持跟随系统、横屏、竖屏，可在操作期间切换。网络连接增加「投屏」，在手机显示整张电脑桌面并按笔尖位置控制鼠标。蓝牙保留普通触摸板与方向选择。旧配对和连接优先顺序均保留。

- [方向与画板状态](../../android-app/app/src/main/java/com/remotevoice/app/PadScreen.kt#L13) 独立于语音。方向保存在触摸板偏好中。进入投屏时清空普通手势，禁止系统截屏，离开、断线、超时及切后台清除帧。投屏中断后需手动重新进入。
- [触控画面](../../android-app/app/src/main/java/com/remotevoice/app/MirrorSurface.kt#L51) 与[坐标和报文](../../android-app/app/src/main/java/com/remotevoice/app/MirrorInput.kt#L6) 共用等比显示矩形，区分手指和系统识别的笔。处理动作历史、旋转、越界和取消。复核时缓存绘制矩形，消除重绘时创建矩形的 Lint 提示。
- [收帧和解码](../../android-app/app/src/main/java/com/remotevoice/app/NetworkMouse.kt#L122) 检查长度、尺寸、图像类型及投屏编号。按需取下一帧，没有无界图像队列。复用现有内层 TLS 和 v4 桥接，未部署服务器变更。
- [Linux 授权](../../linux-touchpad/main.py#L184) 默认关闭，开启接收前可以允许本次接收共享整个桌面。禁止同时显示本应用的配对码。停止后清除授权。[按需取帧](../../linux-touchpad/projection.py#L71) 在工作线程完成，首帧前和发送前核对登录状态，取消任务时释放按键。[绝对定位](../../linux-touchpad/pointer.py#L48) 先移动再按键，桌面分辨率不同则释放并忽略本次操作。

## 验证

| 范围 | 结果 |
|---|---|
| Android | 在 `android-app/` 运行 `./gradlew --offline --max-workers=3 :app:assembleDebug :app:testDebugUnitTest :app:lintDebug`。17 项通过，含 [3 项画板测试](../../android-app/app/src/test/java/com/remotevoice/app/MirrorInputTest.kt)。Lint 0 错误、52 警告 |
| Linux | 使用接收器专用 Python 运行 `REMOTE_INPUT_XVFB=1 xvfb-run -a python3 -m unittest -v`。13 项通过。[网络与 XTEST](../../linux-touchpad/test_network.py) 验证无授权不抓图、锁定不传图、帧编号、按笔和抬笔、旧鼠标及真实 X11 截图和两角定位。[界面](../../linux-touchpad/test_fonts.py) 验证默认关闭、授权冻结、二维码互斥和停止撤销 |
| Android 15 模拟器 | 在本机 Xvfb 建立专用的 1280 × 720 测试画板。通过模拟器到宿主机的直连地址及项目公网服务器分别取帧，使用 ADB 注入笔和手指操作。横屏中心和竖屏中心都对应 (640, 360)。画外黑边无事件。「仅笔」过滤手指后仍接受笔迹。中转从 (320, 180) 画至 (959, 539) 并松键。回到手机桌面后观察到投屏结束和断开 |
| Redmi 实机 | 对照 0.3.1 签名，USB 保留数据覆盖安装，确认新版本和 APK v2 签名。手机按原策略通过 Wi-Fi 直连本机隔离画布，选择横屏后收到图像。ADB 模拟触控笔从 (263, 180) 画至 (903, 539)，捕获按下、移动、抬起。黑边点击未产生事件。核对真实画布尺寸 2174 × 830，系统缩进和留白均参与换算。测试期间系统通知面板获得焦点，停止进一步注入，电脑端结束测试会话 |

调试 APK 为 `~/Downloads/Remote-Voice-0.3.2-8-android-debug.apk`。构建产物、下载副本和 Redmi 已安装 APK 的 SHA-256 均为 `e096670acaaa0dc105e0cd51fd3d6e1a48ddbbde0eed1afe5b03a1d5d3568302`。Linux 通过应用菜单的专用解释器启动新版安装副本，已核对四份程序文件与仓库一致，恢复局域网和中转接收，真实桌面投屏保持关闭。

## 边界

实测画面来自隔离 X11 测试窗口，未投送用户的真实桌面。笔迹来自系统模拟笔事件，未用实体主动笔测量压感、倾角、防误触或端到端延迟。首版支持鼠标左键轨迹，不提供压感和倾角。中转有额外往返延迟，绘图建议优先使用局域网。共享覆盖整个 X11 桌面，仅在当前接收期间授权，停止接收可立即撤销。
