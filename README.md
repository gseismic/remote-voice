# remote-voice

**[安装文件速查与使用指南](docs/INSTALL.md)** · [安装手机 APK](docs/INSTALL.md#安装或更新-android) · [安装 Linux 触摸板](docs/INSTALL.md#安装或更新-linux-触摸板) · [连接与绘图](docs/INSTALL.md#连接与绘图) · [桌面语音客户端](docs/INSTALL.md#语音客户端)

| 本机常用文件 | 位置 |
|---|---|
| 手机安装包 | `~/Downloads/Remote-Voice-0.3.3-9-android-debug.apk` |
| Linux 触摸板安装脚本 | 仓库下的 [linux-touchpad/install.sh](linux-touchpad/install.sh)，首次安装先[准备依赖](linux-touchpad/README.md#安装) |
| Linux 已安装入口 | `~/.local/share/applications/remote-input.desktop`，搜索「Remote Input 触摸板」或运行 `gtk-launch remote-input` |

**Android 0.3.3 (9) 开发版可单独设置投屏方向**。在「触摸板」页点「投屏方向」→「横屏」，连接电脑后点「投屏」即可横看桌面。投屏时可在顶部切换方向，退出后恢复触摸板原来的方向。Linux X11 可通过局域网或服务器向手机共享整个桌面，支持用手指或触控笔点按、拖动和绘图。见[投屏步骤](android-app/README.md#投屏画板)。

首次使用时，电脑打开 [Remote Input 触摸板](linux-touchpad/README.md)，选择接收方式并显示配对码。Android 9 及以上手机从「远程麦克风」首页进入「触摸板」→「扫码配对电脑」，选好连接方式后点「连接电脑」。控制时顶部会显示实际路径。屏幕共享需单独在电脑开启。

也可选「仅蓝牙」。需要手机支持蓝牙 HID 外设，电脑能连接蓝牙鼠标，无需安装接收器。三条路径共用移动、点击、双指滚动和拖动手势。见[操作与连接策略](android-app/README.md#网络触摸板)和 [Remote Input 系统蓝图](docs/design/remote-input-20270101-blueprint.md)。键盘仍在规划中。

语音模式可按编号区分同名电脑，并按列表顺序切换已连接的目标。详见[手机配对、切换和无声排查](android-app/README.md)。Linux 已生成 Remote Voice Mic 调试包，Windows 已接入 VB-CABLE 路由，尚待原生编译。见[桌面设备选择和本机打包](mac-app-tauri/README.md#linux-与-windows-开发版音频)。三台电脑的混合传音仍待实测。下文保留 Mac 0.4.1 交付版说明。

Mac 麦克风硬件损坏的替代方案：**Android 手机采音 → 中继服务器 → Mac 虚拟麦克风**。
全链路自研、完全可控：TLS 加密，按住说话（PTT），手机按下不仅出声、还联动 Mac 端模拟 Fn
触发系统语音输入。

**首次使用语音**时，Mac 0.4.1 打开后点「允许远程语音」，Android 在「远程麦克风」首页点「扫码配对」，扫描一次即可。默认使用 [HTTPS 中继](https://voice-lz.github.ren)，无需终端、手填地址或服务器密码。再次打开时自动恢复，关闭远程语音后重启仍保持关闭。二维码含长期凭据，只给自己的手机扫描。需要撤销所有旧码时，在连接设置中点「重置配对」。

## 使用前

1. 在 Mac 打开 `/Applications/Remote Voice.app` 并允许远程语音，已配对的手机可以直接使用。关闭窗口后 Dock 运行图标会收起，应用在后台继续运行。可从菜单栏的麦克风图标查看状态、恢复窗口或退出。已配对的 Android 会在 Mac 上线后自动连接。目标 Mac 暂时被占用时，Android 会显示「等待 Mac 空闲」。关闭「断线自动重连」后，在 Mac 或网络恢复时点按状态栏重试。Remote Voice 连接中继期间（连接中、等待手机、已桥接、重连中）会阻止 Mac 因空闲进入系统睡眠，屏幕仍可按系统设置自动熄灭；手动断开、连接终止或退出应用后释放，合盖或手动睡眠仍会断开中继。
2. Fn 联动默认开启。手机按住说话时 Mac 按下 Fn，松开时释放。首页提示缺少权限时，点「请求授权」，按 macOS 的提示允许 **Remote Voice**。「打开辅助功能」会打开对应的系统设置，并在 Finder 定位当前安装包。手动打开时，macOS 12 的路径为「系统偏好设置 → 安全性与隐私 → 隐私 → 辅助功能」，较新版本为「系统设置 → 隐私与安全性 → 辅助功能」。更新后已勾选但仍有提示时，用「－」移除旧条目，再用「＋」添加并勾选当前安装包。建议将旧版备份存成压缩包，避免系统把授权写给旧副本。
3. 在 Android 看到「已就绪」后按住说话。需要调整 Fn 联动方式时，打开 Mac 的「连接设置」。使用虚拟麦克风的应用应将输入选为 BlackHole 2ch。

## 构建（scripts/）

```bash
scripts/build.sh all        # 构建中继和 Android，在 Mac 上还会构建并安装 Mac 客户端
scripts/build-server.sh     # 服务器二进制 → server/dist/（含 server-linux 兼容名、arm64、fakephone）
scripts/build-android.sh    # Android debug APK（--release 出未签名 release）
scripts/build.sh linux --debug  # Linux 语音客户端的 DEB，触摸板另用 linux-touchpad/install.sh
scripts/build-mac.sh        # ⚠️ 仅 Mac 上运行：Tauri .app/.dmg（默认构建后装入 /Applications；--debug 快速包；--no-install 只构建）
```

## 语音架构（三端各自独立交付）

```
Android 手机: 按住说话(PTT)              中继服务器                     Mac
┌──────────────────┐  出站TLS  ┌──────────────────────┐  出站TLS  ┌──────────────────┐
│ android-app       │ ───────→│ server (Go)          │────────→│ mac-app / Tauri   │
│ 扫码/手动配对      │        │ 独立配对+Mac 目录路由 │         │ 收流写 BlackHole  │
│ 48k/mono/s16le    │        │ 按设备认证与单独桥接   │         │ +模拟 Fn 触发语音输入│
└──────────────────┘        │ 按IP限速防爆破           │        └──────────────────┘
                            └──────────────────────┘            ↑ 会议/输入法选 BlackHole 2ch
```

| 目录 | 运行端 | 语言 | 介绍 |
|---|---|---|---|
| [`linux-touchpad/`](linux-touchpad/README.md) | Linux X11 | Python | 触摸板接收窗口、独立配对、局域网直连与可选的服务器中转 |
| [`server/`](server/README.md) | 公网 Linux 服务器 | Go（标准库零依赖） | 中继服务器：TLS + 个人配对或共享密码 + Mac 目录（LIST）+ 1:1 桥接 + 按 IP 限速防爆破；`-cert/-key` 加载 Let's Encrypt 证书；含调试工具 `cmd/fakephone` |
| [`mac-app-tauri/`](mac-app-tauri/README.md) | macOS | Rust/Tauri | 唯一受支持 Mac 客户端；首次自动生成设备身份；收流写入 BlackHole，PTT 联动模拟 Fn 触发语音输入；首页出示配对二维码 |
| [`android-app/`](android-app/README.md) | Android 手机 | Kotlin（运行时依赖 ZXing Core 扫码，JUnit 仅测试使用） | 前台服务 + 按住说话（PTT），Mac 目录一键连接、多 Mac 同时连接 + 左右滑动切换，扫码配对（扫 Mac 二维码一步完成配置+连接） |

> Mac 端早期 Python 客户端已归档至 [`backup/mac-app/`](backup/mac-app/README.md)
> （只保留 Tauri 版的决定，PLAN-013）；存储约定兼容，如需恢复 `git mv` 回即可。

- 协议 v4：`[1B type][4B len BE][payload]`；个人配对使用独立在线目录和按设备验证的凭据，见[配对设计](docs/design/pairing-20270101-mac.md)。自托管共享目录模式下，Mac 首次登记设备身份，REGISTER 上报
  设备名与**服务器密码**哈希（server 持久化）；手机认证只带服务器密码的 SHA-256 hex
  （全程无明文），AUTH 带 target（空=登录会话可查目录 LIST，非空=与指定 Mac 建 1:1 桥）；
  IP 滑窗限速（60s/5 失败 → 1m/5m/30m 递增锁）
- `FRAME_TALK=0x0A`：手机→Mac 的说话状态帧，Mac 据此模拟 Fn 触发/放下语音输入，
  帧丢失由重桥/切页时无条件同步纠偏
- 音频：48kHz/mono/s16le/20ms 帧裸 PCM（1920B），server 不解析内容
- 证书模型：客户端对裸地址**自动探测**——先标准 CA+主机名验证，自签自动回落首连信任并固定，
  服务器日后配置 Let's Encrypt 证书自动升级；`rvs://` 显式前缀=强制标准验证。
  自托管共享目录模式下，手机同服务器只需一个密码；多台 Mac 请设相同密码（后注册覆盖，server 日志留痕）

## 语音快速启动

### 1. 服务器（仅自托管时需要）

> 逐命令详解、systemd 托管、日志速查与故障排查见 **server/[DEPLOY.md](server/DEPLOY.md)**。需要 Go ≥ 1.22。

```bash
cd server && go build -o server .
./server -addr :9432 -data ./data
# 公网部署（有域名）追加：-cert fullchain.pem -key privkey.pem
# 客户端始终只填 IP/域名:端口，证书模式自动探测，无需区分
```

### 2. Mac 语音客户端

```bash
brew install blackhole-2ch                  # 虚拟声卡（2ch 已够）
brew install pnpm                           # 或 corepack enable pnpm
cd mac-app-tauri && pnpm install && pnpm run tauri build   # 开发调试用 pnpm run tauri dev
```

默认站点启动后点击「允许远程语音」，首次会显示二维码。已配对后也可点「二维码」添加另一部手机。
会议软件/输入法把麦克风选成 BlackHole 2ch；手机按住说话时 Mac 自动模拟 Fn 触发语音输入。

### 3. Android

```bash
cd android-app && ./gradlew assembleDebug && adb install -r app/build/outputs/apk/debug/app-debug.apk
```

主屏点「扫码配对」，对准 Mac 上的二维码。看到「已就绪」后**按住说话**，松开即停止传输。自托管可长按「扫码配对」手动输入地址和密码，再从目录选择 Mac。已连接多台时可左右滑动切换，长按设备可断开。

## 开发验证

在 Mac 上独立验证 Fn 发送、接收和正式应用联动，见 [Fn 最小测试](labs/fn/README.md)。

```bash
scripts/build.sh all            # 三端构建（按当前 OS 自动取舍）

# 测试
cd server && go vet ./... && go test ./... -count=1 -race
cd mac-app-tauri/src-tauri && cargo test && cd .. && pnpm run build
cd android-app && ./gradlew assembleDebug
```

## 文档索引

- [各端安装文件、启动方式与操作步骤](docs/INSTALL.md)
- 交接档案（项目背景/状态/演进）：[docs/HANDOFF.md](docs/HANDOFF.md)
- 设计与计划：`docs/design/`（多 Mac 自助入网、扫码配对、TLS CA 模式等）、`docs/dev/`（计划/结果/评审，索引见 [docs/dev/INDEX.md](docs/dev/INDEX.md)）
- 部署：server/[DEPLOY.md](server/DEPLOY.md)（服务器）、android-app/[BUILD.md](android-app/BUILD.md)（Android 构建环境）
- 公网域名、HTTPS、证书续期和个人配对见 [voice-lz.github.ren 部署](deploy/voice-lz.github.ren/README.md)。

公网 HTTPS 个人配对在内存中隔离各 Mac，重启后客户端自动重建连接。旧共享目录仍需预登记，原生 TLS 入口只绑定回环地址。
