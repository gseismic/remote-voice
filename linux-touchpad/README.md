# Remote Input 触摸板接收器

适用于使用 systemd-logind 的 Linux X11 桌面。手机需 Android 9 及以上，安装「远程麦克风」0.3.1 (7) 或新版。支持移动、点击、拖动和双轴滚轮。当前仅接收鼠标事件，独立于桌面语音应用。无需蓝牙、管理员权限或开机自启。

## 安装

在当前图形桌面的终端运行。需要 Python 3.10 或更新版本、支持 Xft 的 Tk、中文字体、`ip`、`loginctl` 和 XTEST。Debian / Ubuntu 中相关系统包为 `python3-venv`、`python3-tk`、`fonts-noto-cjk`、`iproute2` 和 `systemd`。

```bash
cd linux-touchpad
venv="${XDG_DATA_HOME:-$HOME/.local/share}/remote-input-venv"
/usr/bin/python3 -m venv "$venv"
"$venv/bin/python3" -m pip install -r requirements.txt
./install.sh
```

若当前环境已经装好依赖，只需执行 `./install.sh`。安装器优先使用上述专用环境，未创建时使用当前 Python。在图形桌面安装时会检查实际字体。程序复制到用户数据目录下的 `remote-input/`，应用菜单「Remote Input 触摸板」会记录解释器的绝对路径。保留该 Python 环境。修改程序后关闭旧窗口，再运行安装脚本更新。开发时也可直接运行 `"$venv/bin/python3" main.py`。

## 使用

1. 打开「Remote Input 触摸板」。勾选「局域网直连」并选手机可达的私网 IPv4 地址。要跨网或希望断线时能从直连切换到中转，另勾选「允许服务器中转」。可以只开其中一项。
2. 点「开启接收」，检查所需路径显示「已就绪」。点「显示配对码」，在手机首页进入「触摸板」→「扫码配对电脑」，核对信息并保存。已配对的手机可跳过扫码。
3. 在手机选择[连接方式](../android-app/README.md#网络触摸板)，点「连接电脑」。核对手机绿色标题和接收器所示的当前路径。局域网使用私网 TCP 39761，中转经 `voice-lz.github.ren` 出站 HTTPS 443，双方建立端到端 TLS。电脑允许中转时会保持服务器登记，即使当前鼠标事件只走局域网。若要完全关闭触摸板的公网连接，请在电脑取消勾选中转。
4. 手机点「断开」或退出页面即可结束本次控制。电脑点「停止接收」或关闭窗口可停止所有路径。检测到桌面锁定、会话不活动或无法确认状态时停止接收。解锁后需重新开启。普通启动不会自动接收。
5. 换手机或配对码泄露时，在电脑停止接收并点「重置配对」。已有的所有授权会失效。重新显示配对码并扫描。

**保管配对码**。它包含长期授权，任何获得配对码的人都有可能在接收开启期间控制桌面。配对窗两分钟后自动关闭，关闭窗口不使旧码失效。主机身份保存在 `~/.config/remote-input/identity.json`，如设置了 `XDG_CONFIG_HOME` 则使用对应目录。只允许一台手机同时控制。

## 排障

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
