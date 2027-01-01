# 安装文件位置与使用指南

2027-01-01 核对。本机仓库根目录为 `~/macbook/pai-studio-agent/remote-voice`。`~` 是当前用户的主目录。下文以 `~/Downloads/` 开头的文件是这台 Linux 电脑上已保存的副本，克隆仓库不会附带这些文件。

**这台 Redmi 和 Linux 电脑已经装好触摸板。** 日常使用直接打开应用，无需再安装。电脑按应用键搜索「Remote Input 触摸板」，手机打开「远程麦克风」→「触摸板」。[直接看连接和绘图步骤](#连接与绘图)。

## 安装文件速查

| 想做什么 | 这台 Linux 电脑上的文件 | 安装到哪里 |
|---|---|---|
| 手机使用触摸板、投屏画板或麦克风 | `~/Downloads/Remote-Voice-0.3.3-9-android-debug.apk` | Android 手机，应用名「远程麦克风」 |
| 用手机控制 Linux 或查看 Linux 桌面 | `~/macbook/pai-studio-agent/remote-voice/linux-touchpad/install.sh` | Linux X11，菜单名「Remote Input 触摸板」。脚本需与同目录源码一起使用 |
| 把手机当作 Linux 麦克风 | `~/Downloads/Remote-Voice-PLAN-060.KTBHuZ/Remote-Voice-0.4.1-linux-amd64-debug.deb` | Debian / Ubuntu amd64，桌面应用「Remote Voice」 |
| 把手机当作 Mac 麦克风 | `~/Downloads/Remote-Voice-0.4.1/Remote-Voice-Mac-0.4.1.zip` | 传到 Mac 后解压，将 `Remote Voice.app` 放入 `/Applications/` |
| 自托管语音中继 | 仓库下 `server/dist/server-linux-amd64` 或 `server/dist/server-linux-arm64` | 按服务器架构选择。使用默认服务时可跳过 |
| 在 Windows 接收语音 | 本机没有已验证的 Windows 安装包 | 在 Windows x64 上[原生构建](#其他平台与中继) |

**只用触摸板和画板，取表中前两项即可。** 仅用蓝牙鼠标时只需手机 APK，目标设备需支持蓝牙鼠标。Linux 的 `.deb` 只负责语音。

### 容易选错的文件

- `~/Downloads/Remote-Voice-0.4.1/` 中的 `Remote-Voice-Android-0.2.2.apk` 是旧语音版。手机请选择上表 **0.3.3 (9)**。0.3.0 只有蓝牙触摸板，0.3.1 已有网络触摸板，0.3.2 开始支持 Linux 投屏，0.3.3 开始可单独设置投屏方向。已能投屏的 Linux 接收器可继续使用。
- `~/Downloads/Remote-Voice-Linux-0.4.1-debug.BKD9is/` 里有一份同名旧 DEB。上表选用 `Remote-Voice-PLAN-060.KTBHuZ/` 下的版本，已核对[交付摘要](dev/PLAN-060-mixed-desktops-OUTCOME.md)和本机构建输出。
- `android-app/app/build/outputs/apk/release/app-release-unsigned.apk` 是未签名产物，不能直接装到手机。本机现存的这份还是 0.2.0。

## 安装或更新 Android

触摸板和画板需要 Android 9 或更高版本。Android 8 可用语音。以下两种方法任选一种。

**从手机安装。** 把上表的 APK 复制到手机「下载」目录，打开手机文件管理器，点该 APK 并按系统提示安装。打开「远程麦克风」即可。只安装现成 APK 无需 Android Studio。

**通过 USB 安装。** 打开开发者选项和 USB 调试，连接电脑后在手机确认授权。部分 Redmi 还需打开「USB 安装」。本机可从任意目录运行以下命令，适用于只连接了一台 USB 手机的情况。

```bash
adb devices
adb -d install -r "$HOME/Downloads/Remote-Voice-0.3.3-9-android-debug.apk"
adb -d shell dumpsys package com.remotevoice.app | grep -E 'versionName|versionCode'
```

正常结果为 `Success`、`versionName=0.3.3`、`versionCode=9`。同签名覆盖可保留配对。遇到签名不一致时保留原应用，找回同签名的安装包。卸载或清除数据会丢失本地配对。安装完成后可拔掉 USB。

**从源码构建。** 按 [Android 构建环境](../android-app/BUILD.md) 准备 JDK 和 SDK。以下命令从仓库根目录运行。

```bash
./scripts/build-android.sh
adb -d install -r android-app/app/build/outputs/apk/debug/app-debug.apk
```

脚本只更新构建目录，下载目录中的版本化副本不会自动更新。若需要核对手机系统分配的 APK 路径，运行 `adb -d shell pm path com.remotevoice.app`。该路径可能随升级变化。

## 安装或更新 Linux 触摸板

在已解锁的 Linux X11 图形桌面操作。需要 Python 3.10 及以上、系统 Tk、中文字体、logind、XTEST 和 `ip`。Wayland 尚未适配。Debian / Ubuntu 的依赖清单见[接收器安装说明](../linux-touchpad/README.md#安装)。

**首次安装**时，从仓库根目录运行以下命令。使用普通用户，专用环境可避免部分 Conda 环境里的中文点阵字问题。

```bash
cd linux-touchpad
venv="${XDG_DATA_HOME:-$HOME/.local/share}/remote-input-venv"
/usr/bin/python3 -m venv "$venv"
"$venv/bin/python3" -m pip install -r requirements.txt
./install.sh
```

**升级**时先关闭接收窗口，在新版仓库的 `linux-touchpad/` 目录更新依赖并重新运行 `./install.sh`。保留专用环境和配对文件。仅更新仓库源码不会改动已安装的副本。

**启动**可搜索「Remote Input 触摸板」，或从图形终端运行 `gtk-launch remote-input`。没有该命令时，也可从任意目录直接启动已安装的副本。

```bash
data="${XDG_DATA_HOME:-$HOME/.local/share}"
"$data/remote-input-venv/bin/python3" "$data/remote-input/main.py"
```

### 安装后的文件

| 本机路径 | 用途 |
|---|---|
| `~/.local/share/applications/remote-input.desktop` | 菜单入口，`Exec=` 记录实际解释器和主程序 |
| `~/.local/share/remote-input/main.py` | 接收窗口主程序 |
| `~/.local/share/remote-input/network.py` | 配对、直连与中转 |
| `~/.local/share/remote-input/pointer.py` | 鼠标输入与桌面会话检查 |
| `~/.local/share/remote-input/projection.py` | 投屏抓帧与画板控制，升级后应存在 |
| `~/.local/share/remote-input-venv/bin/python3` | 菜单启动所用的专用 Python，依赖清单在仓库的 [linux-touchpad/requirements.txt](../linux-touchpad/requirements.txt) |
| `~/.config/remote-input/identity.json` | 电脑配对身份，含私钥和授权信息。不要发送、提交或用其他设备的文件覆盖 |
| `~/.config/remote-input/window.lock` | 单实例运行锁，看到该文件无需删除 |
| 手机应用私有目录 `files/touchpad.pair` | 手机保存的触摸板配对，由应用管理，无需手动复制 |

若自定义了 XDG 路径，表中 `~/.local/share` 对应 `$XDG_DATA_HOME`，`~/.config` 对应 `$XDG_CONFIG_HOME`。安装脚本与启动入口见 [linux-touchpad/install.sh](../linux-touchpad/install.sh)。

## 连接与绘图

1. **首次配对**。电脑选「局域网直连」和手机可达的地址，先不勾「允许投屏至手机」，点「显示配对码」。手机从「触摸板」进入「扫码配对电脑」，核对名称和编号后保存。已配对可跳过。手机首页的「扫码配对」用于语音。
2. **普通触摸板**。电脑点「开启接收」，手机选「仅局域网」并点「连接电脑」。绿色标题会显示实际路径。单指移动、轻点左击、双指滚动或轻点右击，双击后第二下按住可拖动。
3. **投屏绘图**。若电脑正在接收，先点「停止接收」。勾选「允许投屏至手机」并重新开启接收。手机点「投屏方向」→「横屏」，再点「连接电脑」→「投屏」。投屏时点顶部「方向 ▾」「横屏 ▾」或「竖屏 ▾」可随时切换。退出后恢复触摸板方向。普通电容笔用「笔和手」，系统能识别主动笔时可选「仅笔」。当前模拟鼠标左键，不传压感或倾角。
4. **结束**。手机点「触摸板」退出画面，点「断开」结束控制。电脑「停止接收」撤销本次投屏许可。共享覆盖整个 X11 桌面。允许投屏期间配对码按钮会禁用，需给新手机扫码时先停止接收。

同一局域网内建议优先直连，电脑接网线、手机接 Wi-Fi 也可以。跨网时在电脑勾选「允许服务器中转」，手机选择允许中转的策略。要限制触摸板完全在本地工作，电脑关闭中转且手机选择「仅局域网」。[六种策略和蓝牙步骤](../android-app/README.md#网络触摸板) · [连接及投屏排障](../linux-touchpad/README.md#排障)

## 语音客户端

**Linux amd64。** 若要接收手机麦克风，可使用上表已核对的调试包。安装系统包需要管理员权限。以下命令从任意目录运行。

```bash
sudo apt install "$HOME/Downloads/Remote-Voice-PLAN-060.KTBHuZ/Remote-Voice-0.4.1-linux-amd64-debug.deb"
```

安装后应用菜单文件为 `/usr/share/applications/Remote Voice.desktop`，程序为 `/usr/bin/remote-voice-tauri`。在普通用户图形会话打开 Remote Voice，选择 Remote Voice Mic 并点「创建并自动启用」。会议软件选择 Remote Voice Mic。参阅[开发版音频说明](../mac-app-tauri/README.md#linux-与-windows-开发版音频)。

**macOS。** 将上表 ZIP 传到 Mac，解压后把应用放到 `/Applications/Remote Voice.app`，安装 BlackHole 2ch。该开发包未经 Apple 公证，见[已验证安装记录](dev/PLAN-052-mac-install-OUTCOME.md)。在 Mac 点「允许远程语音」，会议软件选择 BlackHole 2ch。Fn 联动权限见 [Mac 使用说明](../mac-app-tauri/README.md#首次使用)。

**手机传音。** 电脑显示语音二维码后，在手机首页点「扫码配对」。已配对则选中电脑，看到「已就绪」后按住说话，松开停止。首次使用按系统提示授权相机和麦克风。[设备选择与无声排查](../android-app/README.md#语音配对与切换)

## 其他平台与中继

下表为从仓库根目录运行脚本后的默认输出位置，支持自定义构建目录的平台以实际脚本输出为准。

| 目标 | 命令 | 默认产物 |
|---|---|---|
| Linux 语音调试包 | `./scripts/build.sh linux --debug` | `mac-app-tauri/src-tauri/target/debug/bundle/deb/Remote Voice_0.4.1_amd64.deb` |
| Mac 语音客户端 | 在 Mac 运行 `./scripts/build-mac.sh --no-install` | `mac-app-tauri/src-tauri/target/release/bundle/macos/Remote Voice.app`，同级 `dmg/` 下生成磁盘映像 |
| Windows 语音客户端 | 在 Windows 运行 `powershell.exe -NoProfile -File scripts/build-windows.ps1` | 预期在 `mac-app-tauri/src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/` 下生成安装程序。尚未原生验证，需另外安装 VB-CABLE |
| 自托管语音服务 | `./scripts/build-server.sh` | `server/dist/server-linux-amd64`、`server/dist/server-linux-arm64`，`server-linux` 为 amd64 兼容名，`fakephone` 是调试工具 |

默认中继为 `voice-lz.github.ren`。本版触摸板的中转地址固定，不随语音服务器设置改变。需自托管语音时，先按当前源码为目标架构重新构建，参阅[服务端部署](../server/DEPLOY.md)和[当前站点部署模板](../deploy/voice-lz.github.ren/README.md)。模板将服务程序放在服务器的 `/opt/remote-voice/server/server-linux`，服务单元放在 `/etc/systemd/system/remote-voice-server.service`。
