# PLAN-062 Linux 网络触摸板实施结果

2027-01-01 14:22（上海） · 基线 `830fece7` · [计划](PLAN-062-linux-network-touchpad.md) · [设计](../design/touchpad-20270101-network.md) · [使用说明](../../linux-touchpad/README.md)

## 交付

手机已通过局域网及公网中继分别控制本机 Linux 的真实 X11 光标。电脑未识别到蓝牙适配器，手机保留「蓝牙优先 → 局域网 → 服务器」策略，当前目标没有关联蓝牙，因此首选局域网。程序以用户身份运行，接收可在窗口立即停止。未启用开机启动，普通菜单启动默认关闭接收和中转。

- [Android 策略与配对码](../../android-app/app/src/main/java/com/remotevoice/app/PadRoute.kt#L8) 定义三个固定选择、两种网络优先顺序和三路自动策略。[保存及关联](../../android-app/app/src/main/java/com/remotevoice/app/PadSetup.kt#L39) 只保留最近一次确认的网络电脑。语音和指针[扫码校验](../../android-app/app/src/main/java/com/remotevoice/app/ScanActivity.kt#L317)分开。
- [控制页面](../../android-app/app/src/main/java/com/remotevoice/app/TouchpadActivity.kt#L266) 逐条尝试，显示实际路径。复核后补充关闭蓝牙或蓝牙不可用时跳过该路径。[网络连接](../../android-app/app/src/main/java/com/remotevoice/app/NetworkMouse.kt#L73) 校验目标证书和令牌，按会话隔离待发事件，限制未确认帧数。中转和语音共用 [HTTP 升级过程](../../android-app/app/src/main/java/com/remotevoice/app/RelayClient.kt#L600)，中转使用独立登记身份。
- [Linux 接收器](../../linux-touchpad/main.py#L114) 允许选择两种接收路径，显示活动状态，提供停止、配对码和重置入口。[配对身份](../../linux-touchpad/network.py#L43) 保存在个人配置目录。目录实测权限 0700，身份文件 0600。[接收逻辑](../../linux-touchpad/network.py#L173) 限制并发控制、按键和滚轮范围，超时松键。[XTEST 输出](../../linux-touchpad/pointer.py#L21) 只支持鼠标。接收器会轮询登录会话状态。
- [中继适配](../../linux-touchpad/network.py#L95) 复用已上线的 v4 个人桥接，内层 TLS 保护指针数据。中继仍可见连接元数据，指针流量计入服务端原有音频帧统计。限定现有项目服务器，未改变生产部署、语音目录或旧客户端。
- 复核发现电脑主动停止时手机可能进入备用路径。调整为接收器先松键并发送结束标记，手机先消费内层通知。复测服务器优先模式，点电脑「停止接收」后手机显示「服务器中转 · 电脑已停止接收」，未再走局域网。物理断网导致标记不可达时仍按通信中断处理。

## 构建与验证

| 检查 | 结果 |
|---|---|
| Android | 在 `android-app/` 运行 `./gradlew --offline --max-workers=3 :app:assembleDebug :app:testDebugUnitTest :app:lintDebug`。手势和报告 11 项、[连接策略和配对](../../android-app/app/src/test/java/com/remotevoice/app/PadRouteTest.kt) 3 项均通过。Lint 0 错误、52 警告，包括对[固定证书校验器](../../android-app/app/src/main/java/com/remotevoice/app/NetworkMouse.kt#L33)的提示，已检查证书有效期与完整指纹比较。外层 HTTPS 使用系统 CA 和域名验证 |
| Linux | 在 `linux-touchpad/` 运行 `REMOTE_INPUT_XVFB=1 xvfb-run -a python3 -m unittest -v`，[8 项测试](../../linux-touchpad/test_network.py)通过，包括握手拒绝、占用、超限、授权轮换、断线、超时、主动停止、模拟会话锁定和隔离 XTEST 双轴滚动。未实际锁定用户桌面 |
| 原中继 | 在 `server/` 运行 `go test ./... -count=1 -race` 通过。真实连接复用了现有 HTTPS 服务 |
| 安装与入口 | `linux-touchpad/install.sh` 安装至当前用户应用菜单。检查入口解释器、X11 图形登录检测及三份程序文件与源码一致。使用该安装副本和本次临时用户单元开启两条接收路径。关闭窗口后可从「Remote Input 触摸板」重新打开 |
| Android 真机 | 对照 0.3.0 (6) 调试签名，ADB `install -r` 保留数据覆盖。验证 APK v2 签名，手机包名 `com.remotevoice.app`、版本 `0.3.1 (7)`。构建产物、下载副本和 Redmi 已安装 APK 的 SHA-256 一致 |

安装包为 `~/Downloads/Remote-Voice-0.3.1-7-android-debug.apk`，SHA-256 为 `8e8402bfe283e6016c1ef877a2c542a1b71ecae13bc65f247d292b71690f57e7`。安装包与配对凭据均未纳入版本库。

## 实机联测范围

1. USB 用于覆盖安装、输入测试手势、读取应用状态和写入本次新生成的专用配对资料。没有 ADB 反向端口转发。先使用临时身份配对隔离桌面，再替换为用户桌面正式身份，清除临时身份文件。接收器二维码实际解码后与配对内容逐字节一致，未以手机摄像头完成实物扫码。
2. Redmi 在本机 Xvfb 测试窗口分别强制局域网和服务器中转，记录 X11 位移、面板轻点、左右键、双击拖动及松键。两条路径都收到预期的五对按下和抬起事件，均捕获按住左键时的移动。中转复测捕获 17 个拖动移动事件。双指由手势单测及接收端滚轮测试覆盖，本次未在实体手机做双指联测。
3. 仅允许服务器时，局域网优先会转到中继。仅开启局域网时，服务器优先会回退直连。复测三路策略跳过未关联的蓝牙，顶部显示目标与「局域网」。当前 Linux 无可用蓝牙，未测试本机真实蓝牙切换。
4. 最终 APK 在当前解锁的 X11 用户桌面分别强制两条路径。每次通过手机触摸板水平滑动 44 个手机像素，测得光标移动 32 个桌面像素，纵向不变，随后恢复原位。局域网路径可观察到来自手机的 TCP 39761 连接。强制中转时该连接不存在，接收器使用出站 HTTPS 和本机回环 TLS。未在用户桌面触发点击或拖动。两端均处在原有网络环境，未另测蜂窝网络或长时间公网抖动。
5. 14:23 再检查时，前台窗口已显示「已停止」，两条通道都已关闭。手机保留三路策略，显示局域网中断、中转未连接。未观察到状态变化的具体经过，不能据此认定所有停止场景都会收到结束标记。未自动重新打开已停止的接收。使用时可依次点电脑「开启接收」和手机「连接电脑」。

## 使用边界

目前只交付 Android 到 Linux X11 的网络指针，需图形桌面、logind、XTEST 和接收窗口。Wayland、键盘和网络文字输入尚未实现。电脑地址变化需重新扫码。若只希望本地控制，请手机选择「仅局域网」且电脑关闭「允许服务器中转」。需撤销所有手机时先停止接收再重置配对。
