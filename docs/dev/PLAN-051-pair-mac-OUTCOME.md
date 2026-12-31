# PLAN-051 允许远程语音与首次扫码结果

[计划](PLAN-051-pair-mac.md) · [设计](../design/pairing-20270101-mac.md)

## Mac 客户端

Mac 0.4.0 → 0.4.1。新站与旧站升级默认等待本机允许，启动时仅恢复已允许的个人连接。新模式独立保存 Mac 设备密钥和手机配对秘密，二维码只含手机所需字段。关闭保留配对，重置轮换手机秘密，保留设备 ID。自定义服务器保留原有连接设置。

Linux 下 pnpm build 和 Rust 36 项测试通过。浏览器通过模拟 Tauri 命令验证允许、二维码渲染、关闭、重置和自定义密码字段切换。macOS 构建采用手动工作流，产物为本地临时签名，不带 Apple 公证。

06:06 macOS 首轮任务 53044826086 完成原生测试，打包时缺少 @tauri-apps/cli-darwin-arm64。已核对 npm 的 2.11.4 元数据并补齐锁文件，保持 CLI 版本不变。

## Android 和中继

- Android 0.2.1 (3) → 0.2.2 (4)。扫码为首页直接入口，长按保留手动添加。按设备保存配对，旧站升级保留旧条目，切换地址留空不再带走上一台的密码。assembleDebug 和 lintDebug 通过（0 错误、56 警告）。APK SHA-256 `59db58c0661be6561af7023d9b10fe320632dd2570ff3aa95bd08446ba197ca2`，签名验证通过。
- 2027-01-01 06:06 在 PLAN-049 的 Redmi 21091116AC 执行 adb install -r，未卸载或清数据。版本核对为 0.2.2 (4)，首次安装时间仍为 2026-11-24 15:14:54。覆盖前后、首次打开新版之前的配置文件哈希一致，大小仍为 889 字节。新建独立 API 35 模拟器验证首页新版本、扫码入口与新域名。
- Go 增加需显式开启的 `-personal-pairing`，新站单元启用。配对会话仅驻内存，在线索引、目录、写权限与旧共享密码分开，保留单 Mac 单桥。通过 vet、全量 race 及 25 轮个人配对回归，覆盖不同设备、错配、离线重连、重置、共享目录隔离及关闭开关。

## 06:11 中继首轮上线与重连修复

a20fb92 上传 23 个文件与 Linux 二进制（SHA-256 `83a24c2f3026373cdb3228cb25ef2df589b3b8d75eae649ecb9c1ee48277a9b5`），Nginx 未改。覆盖前逐文件校验并在新机保留 /root/rv051-a20fb92/previous-093cadd.tar.gz（排除运行数据）。Android 模拟器通过配对码输入连接成功，模拟 Mac 断线后 4 秒重连遇到残留会话，到 40 秒才释放。现改为验证同一设备密钥后对旧连接发 PING，2 秒未响应才切换。新增正常响应和失联接管测试，25 轮配对测试、两轮全量 race、vet 和 Linux 构建通过。

## 06:15 中继复测与扫码校验

- 公网已升级为 `0335a1f`，Linux amd64 SHA-256 `4b10dcf6679a8632e7fc4735ab115fb812c4cd4d1d3537b05be7492f0263381f`。线上源码逐文件校验成功，服务 active，正式共享登记文件不存在。公网 HTTPS /healthz 200，证书校验成功，TLS 1.3 和 /relay 101 正常。
- API 35 模拟器运行新版 APK，使用测试配对码连接模拟 Mac。模拟 Mac 断线 4 秒后重新上线，手机自动重连，按下、松开事件之间收到 101 帧，逐帧 1920 字节。独立协议联测核对目录、桥接、PTT 和一帧随机音频逐字节一致。未在 Redmi 上写入测试配对。
- macOS 构建 53045873833 生成 .app 后 lipo 把路径视作架构参数。修正参数位置。扫码检测用模拟 Tauri 载荷和构建后的真实前端截图，ZXing 3.5.3 解码并交给 Android 调试版 ConfigParser。原固定 248px 在 13 个样例中有 2 个无法定位。改用整像素模块和白边后同一批 13 个均通过，检查了个人 HTTPS 地址、无效 ID 和旧模式。

## 06:21 扫码和保留数据复核

- 临时测试目录使用 `ef558ee` 的 Rust 网络、配对、密码和 TLS 代码，音频接收端为 NullSink。Android 模拟器重启并冷启动 App 后，无需再次输入配对码即可经公网连接。Rust 收到 PTT 按下和释放，101 帧共 193920 字节。联测之后原仓库重新运行 36 项 Rust 测试均通过。
- 扩展至 24 个配对样例，每个分别在 1 倍与 2 倍下截图，发现同一个码的两张截图定位或解码失败。新增 [PairingQr.kt](../../android-app/app/src/main/java/com/remotevoice/app/PairingQr.kt)，首次失败后倒转亮度平面重试一次。用编译出的 Kotlin 实现运行上述 48 张、该码另 6 个比例，54 张全部识别，核对名称、HTTPS 模式、域名与端口，以及无效 ID、旧模式和空白输入。截图验证无法替代实体相机扫码。
- 重新构建 Android 0.2.2 (4) 调试包，lint 为 0 错误、56 警告。**最终 APK SHA-256** 为 `9a64fce69c71caed91b7197c5baff4e75bb23f774ecd7d9294070e0be6281bc8`，取代本结果前段的首轮包。再次核对签名和旧包哈希，06:20:45 在同一台 Redmi 覆盖安装成功，实机 base.apk 与最终文件逐字节哈希相同，配置文件哈希未变，首次安装时间不变。

## 06:24 双端交付

- [macOS 构建 53046998866](https://github.com/gseismic/remote-voice/actions/runs/53046998866) 基于 `ef558ee`，37 项原生测试通过。lipo 双架构验证、临时签名、codesign 严格校验与打包成功。[构建产物](https://github.com/gseismic/remote-voice/actions/runs/53046998866/artifacts/18363863159) 保留 7 天。已下载并核对外层哈希、内层 ZIP 完整性、Info.plist 版本 0.4.1、应用标识 com.remotevoice.mac、可执行位及 Mach-O 的 arm64 和 x86_64 切片。内层 ZIP SHA-256 为 `b72aeb5c2054739e0525ba0f6dec3dc068e88e211eeb8932ac2b697eadcfbb3c`，与构建记录一致。
- 本机交付目录 `~/Downloads/Remote-Voice-0.4.1/` 包含 `Remote-Voice-Mac-0.4.1.zip`、`Remote-Voice-Android-0.2.2.apk` 和 `SHA256SUMS`。Mac 退出旧版，解压后将 Remote Voice.app 放入「应用程序」，再允许远程语音。二维码只给信任的手机扫描。
- 最终 Android 包对应 `90c8982`。模拟器覆盖更新后从已保存的配对自动连回 Rust 客户端，收到按下和松开，100 帧共 192000 字节。Go vet、race、Linux Rust 36 项测试及 HTTPS 健康检查复核通过。相对线上部署提交 `0335a1f` 的 server 和 deploy 无差异，相对 `ef558ee` 的 Mac 构建输入无差异。
- 没有安装到实体 Mac。临时签名未经 Apple 公证。实体机摄像头扫码、Mac 钥匙串授权、BlackHole 2ch 和辅助功能 Fn 联动仍需实机验收。Mac 的允许状态和手机配对分别保存在两端，公开中继对个人会话设总数及单 IP 上限，未限制只有站点所有者能建立自己的配对。
