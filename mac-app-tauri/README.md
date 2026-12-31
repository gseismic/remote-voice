# mac-app-tauri · Rust/Tauri Mac 客户端

`mac-app-tauri/` 是 remote-voice 的 Mac 图形客户端，使用 v4 中继协议与 BlackHole 虚拟声卡。

## 首次使用

1. 在 Mac 上安装 BlackHole，运行 `brew install blackhole-2ch`。
2. 打开 0.4.1，点「允许远程语音」。默认地址为 `https://voice-lz.github.ren`，旧站升级后也需本机明确允许。
3. 在 Android 0.2.2 点「扫码配对」。首次扫码后自动连接，后续打开应用不用重新扫码。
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

核心测试包含帧边界、v3 AUTH/REGISTER 顺序、真实 TCP/TLS TOFU、身份持久化、秘密存储和音频 sink；BlackHole 实际输出需要在 macOS 真机上验证。
