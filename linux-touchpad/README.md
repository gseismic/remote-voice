# Remote Input 触摸板接收器

已安装时搜索「Remote Input 触摸板」，或在图形终端运行 `gtk-launch remote-input`。手机 APK、Linux 语音 DEB 和其他平台的下载位置见[安装文件速查](../docs/INSTALL.md#安装文件速查)。

适用于使用 systemd-logind 的 Linux X11 桌面。手机需 Android 9 及以上，安装「远程麦克风」0.3.2 (8) 或新版。支持移动、点击、拖动、双轴滚轮和可选的投屏画板。旧版 0.3.1 仍可使用普通触摸板。无需蓝牙、管理员权限或开机自启。

## 安装

从仓库根目录开始。安装入口为 [linux-touchpad/install.sh](install.sh)，依赖清单为 [linux-touchpad/requirements.txt](requirements.txt)。本机安装脚本完整路径为 `~/macbook/pai-studio-agent/remote-voice/linux-touchpad/install.sh`。安装时保留整个目录。

在当前图形桌面的终端运行。需要 Python 3.10 或更新版本、支持 Xft 的 Tk、中文字体、`ip`、`loginctl` 和 XTEST。Debian / Ubuntu 中相关系统包为 `python3-venv`、`python3-tk`、`fonts-noto-cjk`、`iproute2` 和 `systemd`。

```bash
cd linux-touchpad
venv="${XDG_DATA_HOME:-$HOME/.local/share}/remote-input-venv"
/usr/bin/python3 -m venv "$venv"
"$venv/bin/python3" -m pip install -r requirements.txt
./install.sh
```

若当前环境已经装好依赖，只需执行 `./install.sh`。安装器优先使用上述专用环境，未创建时使用当前 Python。在图形桌面安装时会检查实际字体。程序复制到用户数据目录下的 `remote-input/`，应用菜单「Remote Input 触摸板」会记录解释器的绝对路径。保留该 Python 环境。修改程序后关闭旧窗口，再运行安装脚本更新。开发时也可直接运行 `"$venv/bin/python3" main.py`。

## 本机入口与升级

| 项目 | 默认位置 |
|---|---|
| 应用菜单 | `~/.local/share/applications/remote-input.desktop` |
| 窗口主程序 | `~/.local/share/remote-input/main.py`，同目录应有 `pointer.py`、`network.py`、`projection.py` |
| 专用 Python | `~/.local/share/remote-input-venv/bin/python3` |
| 电脑身份和配对授权 | `~/.config/remote-input/identity.json`，请保密，升级时保留 |

升级时关闭旧窗口，进入新版仓库的 `linux-touchpad/`，执行以下命令。自定义 XDG 目录时见[安装后的文件](../docs/INSTALL.md#安装后的文件)。

```bash
venv="${XDG_DATA_HOME:-$HOME/.local/share}/remote-input-venv"
"$venv/bin/python3" -m pip install -r requirements.txt
./install.sh
gtk-launch remote-input
```

## 使用

1. 打开「Remote Input 触摸板」。勾选「局域网直连」并选手机可达的私网 IPv4 地址。要跨网或希望断线时能从直连切换到中转，另勾选「允许服务器中转」。可以只开其中一项。
2. 首次使用时，先点「显示配对码」，在手机首页进入「触摸板」→「扫码配对电脑」，核对信息并保存。已配对的手机可跳过扫码。需要[投屏](#允许手机查看桌面)时在这一步勾选「允许投屏至手机」。点「开启接收」，检查所需路径显示「已就绪」。
3. 在手机选择[连接方式](../android-app/README.md#网络触摸板)，点「连接电脑」。核对手机绿色标题和接收器所示的当前路径。局域网使用私网 TCP 39761，中转经 `voice-lz.github.ren` 出站 HTTPS 443，双方建立端到端 TLS。电脑允许中转时会保持服务器登记，即使当前鼠标事件只走局域网。若要完全关闭触摸板的公网连接，请在电脑取消勾选中转。
4. 手机点「断开」或退出页面即可结束本次控制。电脑点「停止接收」或关闭窗口可停止所有路径。检测到桌面锁定、会话不活动或无法确认状态时停止接收。解锁后需重新开启。普通启动不会自动接收。
5. 换手机或配对码泄露时，在电脑停止接收并点「重置配对」。已有的所有授权会失效。重新显示配对码并扫描。

**保管配对码**。它包含长期授权，任何获得配对码的人都有可能在接收开启期间控制桌面。配对窗两分钟后自动关闭，关闭窗口不使旧码失效。主机身份保存在 `~/.config/remote-input/identity.json`，如设置了 `XDG_CONFIG_HOME` 则使用对应目录。只允许一台手机同时控制。

## 允许手机查看桌面

先完成配对。停止接收后勾选「允许投屏至手机」再开启接收。Android 0.3.3 起可在连接前点「投屏方向」预选横屏或竖屏。手机通过局域网或服务器连接，在顶部点「投屏」。投屏时也能切换方向，退出后恢复触摸板方向。详见[方向和触控笔操作](../android-app/README.md#投屏画板)。

- 共享范围为当前 X11 的整个根窗口，多显示器时可能包括全部屏幕。请只向可信手机授权并收起敏感信息。允许投屏的接收期间，本窗口禁止显示配对码。
- 授权在本次开启接收期间有效，其他持有同一配对码的手机在前一个连接断开后也可能连接。手机不请求投屏时不抓取画面。投屏时窗口显示「正在共享」。点击「停止接收」可结束并撤销，锁屏检测触发后也会停止接收。
- 画面在内存中编码，经现有端到端 TLS 连接传输。直连最多 1440 × 1080，中转最多 960 × 720，等比缩小。绘图映射为普通鼠标左键，实时性取决于截屏、网络和解码速度。

## 排障

- **能移动指针但看不到画面**。两端都要升级。核对手机顶部显示网络路径、电脑已允许本次投屏。用安装环境运行 `"$venv/bin/python3" -c 'from PIL import features; print(features.check_feature("xcb"))'` 确认 Pillow 支持 X11 截图。显示器分辨率变化后重新点投屏。

- **窗口中文看不清**。部分 Python 发行版的 Tk 会把中文字体替换为点阵字体 `fixed`。按上面的命令用系统 Python 创建专用环境，安装时核对输出的字体名称。关闭原窗口，再从应用菜单打开。无需重新扫码或调整全局缩放。

- **局域网无法连接**。电脑可以接网线，手机接 Wi-Fi。确认两端可达，留意访客网络隔离、防火墙和多网卡。地址变化后重新打开窗口，选对地址并重新扫码。无需把端口暴露到公网。
- **服务器一直重连**。检查两端网络、系统时间和 HTTPS 访问。中转使用项目现有 v4 服务，不沿用麦克风的自定义服务器设置。连接稳定时不会自动切回更高优先级路径。
- **画面停在未开启**。确认当前登录的会话为已解锁 X11，且有 XTEST 扩展。Wayland 尚未适配。不要用 root 运行。应用菜单失效时检查安装使用的 Python 环境。
- **需要清理**。停止并关闭接收器，移除用户数据目录（默认 `~/.local/share`）里的 `applications/remote-input.desktop` 和 `remote-input/`。先重置配对可使旧码无法用于新身份。

## 开发验证

从本目录运行 `python3 -m unittest -v`。若已安装 Xvfb 和 xauth，可在专用环境中使用隔离显示器验证窗口字体、配对弹窗布局和真实 XTEST 事件。请勿在用户桌面直接设置这个测试开关。

```bash
venv="${XDG_DATA_HOME:-$HOME/.local/share}/remote-input-venv"
REMOTE_INPUT_XVFB=1 xvfb-run -a "$venv/bin/python3" -m unittest -v
```

[网络设计](../docs/design/touchpad-20270101-network.md) · [Android 手势](../android-app/README.md#手势) · [实测结果](../docs/dev/PLAN-062-linux-network-touchpad-OUTCOME.md)
