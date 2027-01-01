# Remote Voice 桌面语音客户端

这里是 Rust/Tauri 语音客户端。Mac 使用 BlackHole，Linux 和 Windows 的音频配置见[开发版音频](#linux-与-windows-开发版音频)。要用手机控制 Linux 鼠标或在手机上绘图，请安装独立的 [Remote Input 触摸板](../linux-touchpad/README.md)。

## 安装包位置

下表列出 Linux 开发机的交付副本。源码构建路径和校验说明见[安装文件速查](../docs/INSTALL.md#安装文件速查)。

| 平台 | 安装文件 | 安装后 |
|---|---|---|
| Mac | `~/Downloads/Remote-Voice-0.4.1/Remote-Voice-Mac-0.4.1.zip` | 传至 Mac 后解压，放到 `/Applications/Remote Voice.app` |
| Linux amd64 | `~/Downloads/Remote-Voice-PLAN-060.KTBHuZ/Remote-Voice-0.4.1-linux-amd64-debug.deb` | 程序 `/usr/bin/remote-voice-tauri`，菜单文件 `/usr/share/applications/Remote Voice.desktop` |
| Windows x64 | 尚无已验证的本机安装包 | 见[原生打包说明](#新平台构建和系统服务) |

## 首次使用

1. 在 Mac 上安装 BlackHole，运行 `brew install blackhole-2ch`。
2. 打开 0.4.1，点「允许远程语音」。默认地址为 `https://voice-lz.github.ren`，旧站升级后也需本机明确允许。
3. 在 Android「远程麦克风」首页点「扫码配对」。首次扫码后自动连接，后续打开应用不用重新扫码。
4. 「关闭远程语音」会断开并保留配对。重置配对会关闭连接并使全部旧码失效。二维码含长期凭据，请勿分享截图。

个人配对将设备密钥和手机秘密单独存放在钥匙串，后备文件为 `~/.config/remote-voice/pairing/perm.secret`。自定义服务器仍可使用共享密码和原生登记。

手机按住说话时，Mac 默认按下 Fn，松开时释放。Mac 的「连接设置」可以关闭 Fn 联动或选择双击模式。使用 Fn 联动时，在 macOS 的「隐私与安全性 → 辅助功能」中允许 Remote Voice。

按住模式下，「放下 Fn」只释放本地模拟的按键，手机仍可继续传音，菜单栏仍显示「正在说话」。在手机松开再按住，Fn 联动恢复。双击模式没有保持按下的键，界面不显示「放下 Fn」。

## 菜单栏

点按主窗口左上角的红色关闭按钮后，窗口和 Dock 中的运行图标会收起，Remote Voice 继续在后台接收手机音频并处理 Fn 联动。点按 macOS 菜单栏的麦克风图标即可查看连接和说话状态，选择「显示主窗口」会恢复原窗口和 Dock 运行图标。

选择「退出 Remote Voice」或在应用前台按 `⌘Q`，会结束中继连接和音频转发，并释放模拟 Fn。

连接中继期间（`连接中`、`等待手机`、`已桥接`、`重连中`），应用会通过 macOS 电源断言阻止系统因空闲进入睡眠，避免 Mac 在手机未连接时睡死导致中继离线；显示器仍可按系统设置自动熄灭。手动断开、连接终止（如认证失败）或退出应用后释放断言。合盖或从 Apple 菜单手动选择睡眠仍由系统执行，会断开中继连接。

## 安装与构建

前置：安装 pnpm（任选其一）：`corepack enable pnpm` 或 `npm install -g pnpm`。
`package.json` 已通过 `packageManager` 字段固定 pnpm 版本。

在 macOS 上构建发布包：

```bash
cd mac-app-tauri
pnpm install
pnpm run tauri dev
pnpm run tauri build
```

`pnpm run tauri build` 会按当前平台生成安装包。签名和公证需要用户自己的 Apple 开发者环境；Linux 只能验证 Rust 核心和 Tauri 构建流程，不能替代 macOS 安装、Keychain 与音频验收。

本机空间不足时，用统一脚本把编译中间文件放到外接卷（目录须已存在，避免卷未挂载时误建）：

```bash
../scripts/build-mac.sh --build-dir /Volumes/data2609/remote-voice-build
```

该模式令 `CARGO_TARGET_DIR=<目录>/target`、`TMPDIR=<目录>/tmp`，`.app` 与 dmg 也生成在 `<目录>/target/<模式>/bundle/`，不占根卷。不加 `--build-dir` 时行为与上面 `pnpm run tauri build` 相同。

注意：该目录首次使用应为空白，**不要**把本机已有的 `src-tauri/target` 直接搬进去。Tauri 构建脚本会记录旧的绝对路径，搬移后增量构建会报找不到 `.../target/.../out/permissions/...`；空间不足时让脚本在新目录全量构建即可，之后的构建就能增量复用。

## 本地数据

- 本机设备身份：优先保存到 macOS Keychain 的 `remote-voice / device-identity`；Keychain 不可用时回落到 `~/.config/remote-voice/device.json`。
- 永久秘密：优先保存到 `remote-voice / permanent-secret`；不可用时回落到 `~/.config/remote-voice/perm.secret`。
- 连接设置、按服务器隔离的 TOFU 记录和可选临时秘密：`~/.config/remote-voice/config.json`。
- 连接历史：`~/.config/remote-voice/history.json`。

回落目录权限为 0700，敏感文件权限为 0600。Python 客户端使用相同的存储约定，可以在两种客户端之间切换。

## 信任与兼容

HTTPS 地址验证公有证书与主机名。原生 TLS 地址可以使用首次信任并固定证书的模式，证书更换需要在 App 内确认。

## 开发验证

```bash
cd mac-app-tauri/src-tauri
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test

cd ..
pnpm run build
node --check web/app.js
```

核心测试包含帧边界、v4 AUTH/REGISTER 顺序、真实 TCP/TLS TOFU、身份持久化、秘密存储和音频 sink。BlackHole 实际输出需要在 macOS 真机上验证。

### 桌面兼容基准

在仓库根目录执行。需要 Go ≥ 1.22 和能运行上述 Rust 测试的构建环境。默认路径不用声卡，两个回录选项会向指定虚拟设备写测试音并单独打开录音流。回录前请退出正在使用该虚拟麦克风的会议、监听和录音应用，以免它们收到测试音或混入其他声音。

```bash
scripts/test-desktop-baseline.sh               # 本地中继 + 假设备，约 20 秒
scripts/test-desktop-baseline.sh --pulse       # Linux 私有 PulseAudio，约 25 秒
scripts/test-desktop-baseline.sh --blackhole   # macOS 唯一的 BlackHole 2ch，约 25 秒
```

- 脚本启动[内存测试中继](../server/testdata/desktop-relay/main.go)。模拟手机先走共享登记，再走个人配对。套接字只连接回环地址，在 TLS 终止之后注入，个人模式实际执行 HTTP Upgrade。测试不使用已有手机配对、生产中继或系统钥匙串。TLS 验证由常规 Rust 测试覆盖。
- Linux 需 `pulseaudio`、`pactl` 和 ALSA 的 Pulse 插件（Ubuntu 的 `libasound2-plugins`）。脚本在私有套接字上创建虚拟输出和重映射源，退出清理。测试流请求每周期 1440 个样本，以实际协商值为准。此脚本只验证 CPAL。安装开发版请参阅 [Linux 语音安装步骤](../docs/INSTALL.md#语音客户端)。
- macOS 需安装 BlackHole 2ch 并支持 48 kHz 双声道，测试进程可能需要录音权限。缺设备、重名或格式不支持时测试失败，不使用系统默认麦克风或扬声器。此选项打开当前源码构建的测试流，已安装的 Remote Voice 保持原样。
- 每种模式各发送 500 个 20 ms 帧，首帧早于按下，尾帧晚于松开。假设备逐样本比较。独立录音流核对左声道的 480000 个样本、首尾标记与静音，输出流首次回调耗时、本地发送到收帧及收帧到录音回调的 p95、末帧到静音的时间。波形仅驻留测试内存。时序定义和实测边界见 [PLAN-054 结果](../docs/dev/PLAN-054-desktop-baseline-OUTCOME.md)。

### 开发版的设备选择与诊断

开发版首次使用时，在「虚拟麦克风」选择 BlackHole 2ch，点击「使用此设备」确认，再在会议软件选择相同输入。授权远程语音和选设备是独立操作。旧版的唯一 BlackHole 2ch 可直接恢复。主动选择后记住系统标识，驱动重装改变标识时必须重选。其他手选输出可能直接外放，务必先确认用途。

「刷新音频设备」只更新列表。「重试音频」只重开当前故障路由，不重新配对。切换期间丢弃旧帧，听写等松手再按。电平表示输出回调实际消费的样本，会议软件能否录到还要看输入选择。

在空闲 Mac 上可从 `mac-app-tauri/src-tauri` 执行 `cargo test --locked --lib audio::desktop::blackhole_worker_silent_start_stop -- --exact --ignored`。该项通过正式工作线程连续打开和停止两次，只写静音。上面的合成回录基准单独验证波形。

### 多台电脑配对

开发版「二维码」窗口会显示本机设备编号的末尾，和手机当前站点中同名电脑的尾号从右向左核对。编号来自该配对码的设备 ID。重置配对可能更改编号，个人配对与共享目录也可能使用不同编号。二维码含凭据，请勿分享。操作和各平台的输入设备见[手机配对与切换](../android-app/README.md#语音配对与切换)。

### Linux 与 Windows 开发版音频

- Linux 编译需要 `libpulse-dev`、`pkg-config` 和 C 编译器。请在普通用户的本机音频会话中选择 Remote Voice Mic，点击「创建并自动启用」。会议软件选 Remote Voice Mic。关闭远程语音只停流。「移除麦克风」撤销本地授权，退出时也会回收本次创建的设备。若服务创建新设备时会改选默认输入，请先在系统中明确选择原有默认设备。PipeWire 兼容服务须单独验收。
- Windows 需自行安装 VB-CABLE。接收端选择 CABLE Input，会议软件选择 CABLE Output。缺少完整组合时检查两端已启用并刷新。手选普通播放设备可能直接外放。应用不安装驱动或改变默认设备。

### 新平台构建和系统服务

从仓库根运行 `scripts/build.sh linux` 构建 Debian 包，`scripts/build.sh linux --debug` 构建调试包。除 Tauri、Rust、pnpm 外，需要 WebKitGTK 4.1、GTK、libpulse、D-Bus 开发库和 pkg-config。运行时使用用户会话的 Secret Service 和本地 PulseAudio 套接字。没有 logind 空闲抑制权限时会提示降级。Linux 关闭窗口即退出，需要后台使用时请最小化。

在 Windows x64 MSVC 开发环境执行 `powershell.exe -NoProfile -File scripts/build-windows.ps1` 构建当前用户 NSIS 安装包。需提供 WebView2 和单独安装的 VB-CABLE。成功建立托盘后关窗可从托盘恢复或退出。没有托盘时不隐藏窗口。Windows 代码尚需原生构建和实录验证。

新平台将个人配对、共享身份与密码分别保存到系统凭据库。若遇到读取失败，请先解锁或恢复原凭据。旧测试目录或明文数据需要单独迁移，当前版本不会自动合并或覆盖。卸载前保留配置和系统凭据以便恢复配对。
