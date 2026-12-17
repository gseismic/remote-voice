# PLAN-049 Android 主界面显著显示版本号并更新真机结果

2026-12-18 04:07（上海），基线 `b95a0f9`，对应
[实施计划](PLAN-049-android-version-display.md)。

## 结论

Android 主界面顶部品牌栏右侧新增常驻版本徽标，显示 `v0.2.1 (3)`；版本文本由
`BuildConfig.VERSION_NAME` / `BuildConfig.VERSION_CODE` 运行时填入。应用版本提升为
`0.2.1`（versionCode 3）。最终 debug APK 已通过 `adb install -r` 覆盖安装到 Redmi
真机，应用数据保留，界面顶部确认显示 `v0.2.1 (3)`。

安装前真机为 `0.2.0 (2)`（2026-11-24 安装，对应 PLAN-041 时的 APK）；本次更新同时包含
其后的 PLAN-045 源码修复。

## 实施记录

| 项目 | 结果 |
| --- | --- |
| 版本与构建配置 | [build.gradle.kts](../../android-app/app/build.gradle.kts) 设 `versionCode = 3`、`versionName = "0.2.1"`，并启用 `buildFeatures.buildConfig = true` |
| 主界面版本徽标 | [activity_main.xml](../../android-app/app/src/main/res/layout/activity_main.xml) 在品牌行设置图标左侧新增 `text_version`（胶囊边框、等宽粗体 12sp、常驻可见）；[MainActivity.kt](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt) 在 `onCreate` 用 `getString(R.string.version_badge, ...)` 填入版本；[strings.xml](../../android-app/app/src/main/res/values/strings.xml) 新增 `version_badge` 格式 |
| 说明文档 | [android-app/README.md](../../android-app/README.md) 说明主界面顶部常驻显示版本号 |
| 真机安装 | Redmi 21091116AC（Android 13 / API 33，adb `5LFAJ7TWUGUCCERO`）覆盖安装成功；`dumpsys package` 显示 `versionCode=3`、`versionName=0.2.1`、`lastUpdateTime=2026-12-18 04:07:34`，`firstInstallTime` 仍为 `2026-11-24 15:14:54` |
| 数据保留 | 安装前后 `shared_prefs/config.xml` 均为 889 字节、mtime `2026-12-18 03:38`；启动后仍载入原 Mac 设备条目 `MacdeMacBook-Pro` |

## 验证

| 项目 | 结果 |
| --- | --- |
| 构建与 lint | `./gradlew --offline --max-workers=2 assembleDebug lintDebug` 成功；lint `0 errors, 56 warnings`（与修改前警告数持平，无新增） |
| APK 元数据 | `aapt2 dump badging`：`versionCode='3' versionName='0.2.1'` |
| 签名 | `apksigner verify` 通过，APK Signature Scheme v2 有效；签名证书 SHA-256 `fd3d6348c6742ba4d7a7f551d37c7da9b38aded9221a7fb399edbc6ddb42fe98`，与原安装及本机 `~/.android/debug.keystore` 一致 |
| APK 产物 | `android-app/app/build/outputs/apk/debug/app-debug.apk`，SHA-256 `c0d5576cbfcc2287ca203a5b8106305d8e660f6e93aa58479b7f3100bb8a5f77` |
| 真机界面 | 启动 `MainActivity` 后 `uiautomator dump` 读取 `resource-id=com.remotevoice.app:id/text_version` 的文本为 `v0.2.1 (3)`，bounds `[648,148][892,214]`；截图确认版本徽标位于顶部品牌栏右侧、设置图标左侧且未被遮挡 |

## 遗留与说明

- 本次仅更新本机 adb 连接的真机与本地构建产物；未改动服务器、中继或 Mac 客户端。
- 旧 APK（PLAN-041 下载入口 `http://192.168.1.103:19433/Remote-Voice.apk`）对应的局域网下载服务在当前环境未运行，本次未更新该下载入口；如需分发可直接使用上述最终 APK 产物。
- 「停止服务」按钮仅在关闭自动重连且断线待重试时出现在品牌行，本次未在真机切换该状态验证窄屏排布；正常主界面截图确认徽标完整显示。

## 改动文件

- `android-app/app/build.gradle.kts`
- `android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt`
- `android-app/app/src/main/res/layout/activity_main.xml`
- `android-app/app/src/main/res/values/strings.xml`
- `android-app/README.md`
- `docs/dev/PLAN-049-android-version-display.md`、本结果文件、`docs/dev/INDEX.md`
