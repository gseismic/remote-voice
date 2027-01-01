# PLAN-066 投屏方向单独选择实施结果

2027-01-01 16:43（上海） · 基线 `c1e8d392` · [计划](PLAN-066-projection-orientation.md) · [设计](../design/touchpad-20270101-orientation.md) · [使用说明](../../android-app/README.md#投屏画板)

## 交付

Android 0.3.3 (9) 已保留数据安装到 Redmi。已将这台手机的投屏预设选为横屏，普通触摸板保留竖屏。连接电脑后点「投屏」应用预设，投屏中点顶部下拉按钮也可更改。升级后首次打开触摸板会继承旧方向，随后分别记忆。没有改动长按手势、按键映射、接收器或中转服务。

- [方向控制](../../android-app/app/src/main/java/com/remotevoice/app/PadOrientation.kt#L30) 分开保存两个方向。连接前的[投屏方向按钮](../../android-app/app/src/main/res/layout/activity_touchpad.xml#L147)和投屏中的顶部按钮使用同一个选择菜单。[仅蓝牙](../../android-app/app/src/main/java/com/remotevoice/app/TouchpadActivity.kt#L233)下隐藏预设。
- 复核[投屏开始](../../android-app/app/src/main/java/com/remotevoice/app/PadScreen.kt#L57)和[退出](../../android-app/app/src/main/java/com/remotevoice/app/PadScreen.kt#L97)的状态切换。退出时关闭方向菜单，清除画面，恢复普通方向。旋转沿用[输入释放处理](../../android-app/app/src/main/java/com/remotevoice/app/TouchpadActivity.kt#L167)。

## 验证

| 环境 | 操作和结果 |
|---|---|
| Android 构建 | 在 `android-app/` 运行 `./gradlew --offline --max-workers=3 :app:assembleDebug :app:testDebugUnitTest :app:lintDebug`。19 项单测通过，包含[旧偏好映射及异常值](../../android-app/app/src/test/java/com/remotevoice/app/PadOrientationTest.kt)。Lint 0 错误，52 项警告，与 0.3.2 相同 |
| Android 15 模拟器 | 从 0.3.2 竖屏设置覆盖升级。预选横屏后普通页保持竖屏。直连本机 Xvfb 的 1280 × 720 画布，进入投屏得到 2204 × 926 横向画面区域，切竖屏后为 1080 × 2050。两次点按区域中心都在电脑 (640, 360) 按下和释放。未重连。返回触摸板恢复竖屏，再次投屏应用上次选择 |
| 异常和持久化 | 横屏投屏打开方向菜单时停止接收，菜单关闭并恢复竖屏。重启应用仍记得两个方向。电脑拒绝共享后提示原因并恢复竖屏触摸板。把普通方向改成跟随系统，投屏预设仍为横屏。「仅蓝牙」下无投屏预设 |
| USB Redmi | 核对原安装包和 0.3.2 下载副本，确认新版同签名，执行 `adb install -r` 成功。核对 0.3.3 (9) 和 APK v2 签名，原电脑和连接策略保留。手机打开「投屏方向」选横屏，确认触摸板仍显示竖屏 |

本机构建输出、[下载目录副本](../INSTALL.md#安装或更新-android) `~/Downloads/Remote-Voice-0.3.3-9-android-debug.apk` 和 Redmi 已安装 APK 的 SHA-256 均为 `b20bcc422c675ceb02364b3f6ed5b3a373d51c24570bc2028e627bc5906dd661`。

此次投屏切换和定位测试使用模拟器及隔离画布。实机检查覆盖升级和方向预设，未投送用户桌面，未重复测试服务器中转。测试会话和临时模拟器已关闭。
