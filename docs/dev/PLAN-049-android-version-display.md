# PLAN-049 Android 主界面显著显示版本号并更新真机

- 日期 2026-12-18（Asia/Shanghai）
- 基线 `b95a0f9`

## 背景与目标

手机当前安装 `com.remotevoice.app` 0.2.0（versionCode 2，2026-11-24 安装，APK SHA-256
`907defb0…`，对应 PLAN-041 产物），而仓库源码已包含 PLAN-045 的修复并停在
`069747d`，本地 APK 产物也早于该提交；应用界面没有版本号，无法从手机直接确认是否最新。

目标：

1. Android 应用在主界面顶部品牌栏的显著位置常驻显示版本号，文本直接读取构建生成的
   `BuildConfig.VERSION_NAME` 与 `BuildConfig.VERSION_CODE`，避免界面字面量与应用清单脱节。
2. 将本次发布版本提升为 `0.2.1`（versionCode 3），使新旧安装包可通过版本号区分。
3. 重新构建 debug APK、执行 lint/签名验证，使用 `adb install -r` 覆盖安装到已连接的
   Redmi 真机（保留配对配置），在真机界面确认版本号显示；更新 android-app 说明文档。

## 范围与不做事项

- 修改 `android-app/app/build.gradle.kts`、`android-app/app/src/main/res/layout/activity_main.xml`、
  `android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt`、`android-app/README.md`。
- 不改中继协议、服务器与 Mac 客户端，不改变配对/连接/采音行为。
- 不卸载手机应用、不清除应用数据；不重新签名或更换 release 流程。

## 当前状态与约束

- 已连接设备 adb id `5LFAJ7TWUGUCCERO`（Xiaomi 21091116AC，Android 13 / API 33），
  已安装版本 0.2.0(2)，debug 签名证书 SHA-256 `fd3d6348…`，与本机
  `~/.android/debug.keystore` 一致，可覆盖安装。
- V3.2 主界面品牌行布局为：`RV` 标志 + 标题/`REMOTE MIC` 列 + 可选「停止服务」按钮 + 设置图标。
- AGP 8.5.2 默认不生成 `BuildConfig`，需在 `android` 块启用 `buildFeatures.buildConfig`。

## 实施步骤

1. `build.gradle.kts` 设 `versionCode = 3`、`versionName = "0.2.1"`，并启用 `buildConfig = true`。
2. `activity_main.xml` 在品牌行右侧（设置图标左侧）增加 `TextView` `@+id/text_version`，
   使用胶囊边框、等宽字体、12sp，常驻可见；`MainActivity.onCreate` 设置文本为
   `v${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})`（即 `v0.2.1 (3)`）。
3. 更新 `android-app/README.md` 说明主界面顶部显示版本号。
4. 在 `android-app/` 执行 `./gradlew --offline --max-workers=2 assembleDebug lintDebug`，
   用 `apksigner verify --print-certs/--verbose` 和 `aapt2 dump badging` 核对签名、版本号。
5. `adb install -r app/build/outputs/apk/debug/app-debug.apk` 覆盖安装并启动应用；用
   `dumpsys package`、`uiautomator dump`/截图核对已安装版本为 0.2.1(3)、界面顶部可见版本号，
   且原应用数据保留。
6. 记录结果文件、更新 `docs/dev/INDEX.md`，中文提交并推送。

## 验证方式与完成标准

- 编译、`lintDebug` 通过，无新增错误。
- APK 的 `versionName=0.2.1`、`versionCode=3`，签名证书与真机原安装一致，v2 签名有效。
- 真机 `dumpsys package com.remotevoice.app` 显示 versionName 0.2.1 / versionCode 3，
  `uiautomator dump` 或截图可读到主界面顶部的 `v0.2.1 (3)`；覆盖安装未清除应用数据。
- 相关文档、结果文件、索引已提交并推送。

## 风险与回滚

- 品牌行在显示「停止服务」按钮时变窄：版本徽标固定宽度较小，标题列保留权重，
  必要时以真机/截图复查；如截断明显则调整布局后再验证。
- 覆盖安装失败（签名不一致等）时先核对 `apksigner` 证书，不卸载旧应用，保留配对数据。
- 回滚可回退本次提交并重新构建旧版本覆盖安装；不涉及服务端或数据迁移。
