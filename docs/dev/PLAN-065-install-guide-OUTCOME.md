# PLAN-065 安装文件与使用说明更新结果

2027-01-01 16:16（上海） · 基线 `8397571b` · [计划](PLAN-065-install-guide.md) · [安装使用指南](../INSTALL.md)

## 变更

- [项目首页](../../README.md) 增加手机 APK、触摸板脚本与应用菜单的常用路径，链接到[安装文件速查](../INSTALL.md#安装文件速查)。标明本机下载副本、仓库构建输出、安装后入口及私有配置的区别。
- [Android 使用说明](../../android-app/README.md) 和[构建指南](../../android-app/BUILD.md) 改用当前的触摸板与语音独立扫码流程，明确相对路径起点、USB 与无线设备选择、版本核对和同签名保留数据升级。修正旧版签名冲突时直接卸载的建议。
- [Linux 接收器说明](../../linux-touchpad/README.md) 补充菜单、启动命令、环境、程序文件、升级和配对顺序。[桌面语音说明](../../mac-app-tauri/README.md) 列出各平台安装包并修复失效的手机配对链接。

## 核验

| 项目 | 结果 |
|---|---|
| Android | Gradle 调试 APK 与下载副本逐字节一致。已连接 Redmi 报告 0.3.2 (8)，安装包 SHA-256 与[上次交付](PLAN-064-mirror-OUTCOME.md)一致。未签名 release 目录仍为旧版 0.2.0 |
| Linux 触摸板 | 核对菜单 Exec 路径，desktop-file-validate 通过。安装目录四个 Python 文件与仓库一致，专用环境 Pillow XCB 可用。仅确认配对文件存在，未读取内容 |
| Linux 语音 | 两个同名的 0.4.1 DEB 摘要不同。选取与当前调试输出逐字节一致的 [PLAN-060](PLAN-060-mixed-desktops-OUTCOME.md) 版本。dpkg-deb 核对包名、架构、程序和菜单路径，apt-get 模拟安装识别为 remote-voice 0.4.1 amd64。本机未安装该系统包 |
| Mac、Windows 和中继 | Mac ZIP 按交付清单校验通过并确认包含 Remote Voice.app。Windows 标示为构建预期。核对中继脚本、amd64 兼容文件和站点服务单元。未进行异平台安装或远程部署 |
| 文档 | 检查相对链接、章节锚点、指南中的本机路径、Shell 代码块语法与 Git 空白字符。命令仅做静态检查和只读核验，未实际执行安装、卸载或升级 |

本次仅更新文档。下载目录副本不会随仓库分发，拷贝到其他电脑后路径可能不同。
