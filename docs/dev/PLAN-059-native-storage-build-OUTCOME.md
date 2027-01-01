# PLAN-059 系统凭据、后台能力与打包结果

2027-01-01 08:35（上海） · [计划](PLAN-059-native-storage-build.md) · 基于 `c73b579`

## 实施与审查

- [平台凭据](../../mac-app-tauri/src-tauri/src/storage/native.rs) 使用 Linux Secret Service 与 Windows 本机通用凭据。keyring 的 Windows 默认持久化策略不符合本项目要求，改用 windows-sys 的 CRED_PERSIST_LOCAL_MACHINE。Windows 检查字节上限，读取后释放系统缓冲。两端写后回读，只在本地保留来源标志。已知来源失效、不可访问、无效身份和未迁移文件阻止自动新建。未实现用户主动明文文件回退或自动迁移。
- 一审检查 [个人配对](../../mac-app-tauri/src-tauri/src/pairing.rs)、[设备身份](../../mac-app-tauri/src-tauri/src/identity.rs) 和[密码](../../mac-app-tauri/src-tauri/src/secrets.rs) 的真实调用。保留 Mac 旧流程，非 Mac 在系统库出错时不走原有文件回退，读失败时不删除旧凭据。[启动](../../mac-app-tauri/src-tauri/src/controller.rs) 连接失败写入事件。系统存储拒绝和锁定部分共用提示，尚未完成所有错误细分。Windows 发现旧测试配置会阻断新建并提示迁移，目前没有自动导入界面。
- 二审检查 [电源](../../mac-app-tauri/src-tauri/src/power.rs)、[托盘](../../mac-app-tauri/src-tauri/src/tray.rs) 和 [页面](../../mac-app-tauri/web/app.js)。Linux 关闭窗口退出，logind 只抑制 idle。Windows 同一线程申请与释放系统唤醒，托盘创建后才能收起，首次收起提示。收起窗口作废在途配对预览并清理页面载荷。前台关闭、主动退出和资源释放需要分别做原生回归。
- 保留 Mac 入口，新增 [Debian 脚本](../../scripts/build-linux.sh) 与 [Windows x64 NSIS 脚本](../../scripts/build-windows.ps1)。原来的 `all` 行为保持不变。修正 Debian 描述和重复依赖。未安装、部署或切换用户现有软件。

## Linux 本地检查

`cargo check --offline --lib`、前端构建、脚本语法与 `git diff --check` 通过，已有 EventNotify.kind 警告。用 `scripts/build.sh linux --debug` 生成内嵌前端的 amd64 调试包。核对 dpkg 元数据与 ELF 依赖，包含 libpulse、D-Bus、WebKitGTK 4.1 和 GTK 3。沿用内部版本 0.4.1，非签名发布版。

本次产物 `mac-app-tauri/src-tauri/target/debug/bundle/deb/Remote Voice_0.4.1_amd64.deb` 约 57 MiB。下载目录副本的 SHA-256 已核对，为 `ed7a28ae1cc689759b3972fb8b5c52a0c7e1a38f3e862b7776f4d0623ffe5e18`。

## 交给后续测试的范围

1. Linux 在独立用户下安装调试包。新建、重启、关闭远程语音、移除自管麦克风和退出分开验证。实际检查 Secret Service 缺失、锁定、拒绝、旧身份损坏。原生 Pulse 和 pipewire-pulse 分开执行 [T03–T05、T07–T10、T12–T14](../design/desktop-20270101-cross-platform.md#112-关键用例)，特别是禁止迁移、晚开录音和崩溃残留。仅在客户端内见到电平不能替代会议软件实录。
2. Windows 在 x64 MSVC 本机运行 `scripts/build-windows.ps1`。检查 NSIS、WebView2、未安装驱动提示、安装后的双端 ID 恢复、禁用录音端、托盘找回、睡眠断言和凭据库。未在 Windows 执行构建或测试，尚无 Windows 安装包。
3. Mac 对最终源码回归旧设置、配对、按键、菜单和电源。阶段 E 的 Android 通用文案、同名目标区分、三机切换与持续运行仍待实施。按用户要求未再次登录其他机器或执行全量测试。
