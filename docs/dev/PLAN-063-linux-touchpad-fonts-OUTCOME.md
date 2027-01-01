# PLAN-063 修复 Linux 触摸板窗口字体实施结果

2027-01-01 14:31（上海） · 基线 `3b810264` · [计划](PLAN-063-linux-touchpad-fonts.md) · [安装说明](../../linux-touchpad/README.md#安装)

## 结果

旧菜单指向 Conda Python，其 Tk 无法访问系统安装的 Noto Sans CJK SC，实测解析为 fixed 点阵字体。使用系统 Python 3.10 单独创建 `~/.local/share/remote-input-venv`，应用菜单已更新。未改系统 Python、桌面设置、接收协议、手机应用或配对身份。旧窗口无活动连接，已关闭并重新打开接收窗口，保留两条路径勾选，接收仍关闭。

| 复现截图 | 修复后 |
|---|---|
| ![点阵字体](../ui-design/remote-input/linux-before.png) | ![系统中文字体](../ui-design/remote-input/linux-after.png) |

对照图来自同一个 Xvfb 配置，使用示例主机名和地址。客户区从 339 × 409 变为 438 × 543。旧版按物理 81 DPI 渲染 10 磅说明文字，新版采用桌面 96 DPI、Noto Sans CJK SC 11 磅正文和 12 磅按钮。

- [渲染](../../linux-touchpad/main.py#L25) 读取 Xft.dpi，缺失时按物理尺寸估算且至少 96 DPI。为正文、按钮、地址框和弹窗选择中文字体，改善接收时禁用地址的对比度。
- [安装器](../../linux-touchpad/install.sh#L4) 优先使用专用环境。有图形会话时验证实际字体，若退回 fixed 则在覆盖菜单前中止。无 DISPLAY 时仅检查导入，仍应按文档用支持 Xft 的 Tk。
- [窗口测试](../../linux-touchpad/test_fonts.py) 隔离真实身份并验证字体、控件尺寸和配对弹窗。96 与 144 DPI 分别通过。另检查停止、接收、失败状态及真实桌面窗口。旧环境用临时安装目录实测拦截成功。
- 使用专用环境执行 `REMOTE_INPUT_XVFB=1 xvfb-run -a python3 -m unittest -v`，9 项通过。依赖检查、安装脚本语法和桌面入口校验通过。用独立配置在 Xvfb 执行 `gtk-launch remote-input`，实际窗口为 438 × 543。此次仅修复 Linux 界面，未重复手机联测。
