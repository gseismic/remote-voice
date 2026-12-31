# 让一部 Android 手机成为三种桌面系统的麦克风

**Remote Voice 桌面接收端详细设计** · 2027-01-01 · 基线 `90c89825` · [PLAN-052](../dev/PLAN-052-desktop-design.md)

> 本文定义待实现的行为。现有 macOS 客户端是兼容基准。Windows 和 Linux 尚未完成产品验收。第 12 节单列已做的 Linux 实验及其证据边界。

[方案取舍](#3-方案取舍) · [用户操作](#4-用户看到的操作) · [接口](#5-代码边界与接口) · [音频状态](#6-音频状态与实时行为) · [分平台实现](#7-各平台如何提供麦克风) · [听写](#8-听写与按住说话) · [配置和后台](#9-配置凭据与后台运行) · [交付](#10-交付顺序与回退) · [验收](#11-验收方案) · [实验](#12-已有实验与待验证事项)

## 1. 用户目标与首版承诺

用户在 Windows 电脑上开会，随后切到 Linux 工作站录音，仍可以回到 Mac 使用按住 Fn 听写。手机沿用同一个应用。每台电脑只配置一次，日常操作只有选电脑、按住说话和松开。会议或录音软件用自己的麦克风选择器接收声音，无需接入 Remote Voice 的协议或插件。

优先交付三平台的**可在会议和录音软件中选择的麦克风**。系统听写作为独立能力，保留 Mac 已有操作，新平台首版由用户自行启动听写。只有在目标应用实际录到手机声音、松开后回到静音、切换电脑没有错投时，才算麦克风链路通过。

| 首版目标环境（拟定验证范围） | Remote Voice 写入 | 用户在其他应用选作麦克风 | 听写与窗口行为 |
| --- | --- | --- | --- |
| 现有 macOS 支持环境 | 已安装的 BlackHole 2ch | BlackHole 2ch | 保留 Fn 按住、双击、停用联动以及菜单栏 |
| Windows 11 x64 | VB-CABLE 的 `CABLE Input` 播放端 | `CABLE Output` 录音端 | 默认仅传音，托盘可用时关闭收起 |
| Ubuntu 22.04 x86_64，PulseAudio | 应用管理的虚拟输出 | Remote Voice Mic | 默认仅传音，关闭行为见第 9 节 |
| Ubuntu 24.04 x86_64，PipeWire + pipewire-pulse | 同一套 Pulse 客户端接口 | Remote Voice Mic | X11 和 Wayland 均不依赖模拟键盘传音 |

发行版和架构用于限定首轮测试成本，实际能力靠运行时检测。其他发行版、Windows ARM64、纯 ALSA、没有 Pulse 兼容服务的 PipeWire、沙箱安装包暂不承诺。保留 [Mac 现有功能](../../mac-app-tauri/README.md)，避免为三端统一削弱已有体验。

**范围边界**　沿用当前 Android、Go 中继和 v4 线协议。设备登记、生产中继入口、域名、部署及其权限策略由另一分支负责，本文只使用现有连接结果。无需修改服务器或等待该分支才能用本地测试中继验收。此次不引入语音识别服务、自研内核驱动、反向音频、编解码升级或新的常开采音模式。

## 2. 从现有实现出发

仓库链接均相对于本文，行号对应文首基线。后文出现的新类型、命令、数值门槛和文件布局是设计约定。

| 已有实现 | 对设计的约束 |
| --- | --- |
| [Android 选择目标](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L389)、[重桥同步](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L539)、[发帧条件](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L609) | 多桥同时在线，只有选中的桥接收本轮音频。切换时停旧采集、重建采集并同步 PTT。不能把所有在线电脑都当作当前目标。 |
| [Android 发送实现](../../android-app/app/src/main/java/com/remotevoice/app/RelayClient.kt#L192) | AUDIO 由采集线程发送，TALK 由另一个执行器尽力发送。TALK 之间有顺序，TALK 与首尾音频之间没有相同保证。 |
| [v4 帧定义](../../mac-app-tauri/src-tauri/src/protocol.rs#L6)、[桌面 AUTH](../../mac-app-tauri/src-tauri/src/relay.rs#L560)、[服务端角色分派](../../server/internal/server/server.go#L256) | 保留个人配对 `paired-mac` 与自定义共享模式 `mac` 两种角色、`proto=4`、设备 ID、既有目录和二维码字段。在界面层显示“电脑”，不向旧端发送新角色。 |
| [建桥与音频](../../mac-app-tauri/src-tauri/src/relay.rs#L731)、[状态更新](../../mac-app-tauri/src-tauri/src/controller.rs#L689) | 即使 `sink.start()` 失败，仍然产生 `PeerOnline`。手机看见的桥接成功无法证明电脑音频可用。 |
| [音频接口](../../mac-app-tauri/src-tauri/src/audio.rs#L27)、[创建输出](../../mac-app-tauri/src-tauri/src/audio.rs#L61)、[控制器注入点](../../mac-app-tauri/src-tauri/src/controller.rs#L257) | 可保留 `AudioSink`。当前从默认音频后端按名称子串取第一个设备，设备重名或多线缆时有错投风险。 |
| [默认设置](../../mac-app-tauri/src-tauri/src/config.rs#L58)、[设备下拉框](../../mac-app-tauri/web/app.js#L127)、[说话提示](../../mac-app-tauri/web/app.js#L213) | 前后端都有 BlackHole 默认值，前端还写死“0 丢帧”。需改为显示实际选择、状态和计数。 |
| [按键](../../mac-app-tauri/src-tauri/src/keyinject.rs#L95)、[防休眠](../../mac-app-tauri/src-tauri/src/power.rs#L24)、[托盘](../../mac-app-tauri/src-tauri/src/controller.rs#L1052) | 非 Mac 路径有空实现或未挂载。函数返回成功不能当成操作系统已执行。 |
| [凭据接口](../../mac-app-tauri/src-tauri/src/storage.rs#L10)、[身份读取](../../mac-app-tauri/src-tauri/src/identity.rs#L29)、[密码保存](../../mac-app-tauri/src-tauri/src/secrets.rs#L47) | 现有 `Option/bool` 难区分新用户、暂时锁定、数据损坏。新平台不能直接依赖 macOS 的 `security` 命令和文件回退。 |

## 3. 方案取舍

### 3.1 桌面应用与用户操作

| 候选 | 优点 | 代价与结论 |
| --- | --- | --- |
| 三个平台各自原生开发 | 容易跟随系统交互 | 连接、重连、二维码、错误处理需三次实现，修复容易分叉。放弃。 |
| 共用 Rust 核心，各自做 UI | 网络一致，平台控件原生 | 当前界面以状态与设置为主，三套 UI 的成本偏高。暂缓。 |
| 共用 Tauri、Rust 核心和 Web UI，按能力显示差异 | 沿用已验证的 Mac 路径，网络和交互只维护一份 | 必须显式建模平台能力和资源释放。采用。 |

| 用户如何选择输出 | 好处 | 风险 | 决定 |
| --- | --- | --- | --- |
| 全自动选第一项或系统默认 | 没有设置步骤 | 可能从扬声器外放或选中另一根线缆 | 禁止默认回退 |
| 直接列出所有播放设备 | 兼容特殊设备 | 用户容易把录音端与播放端弄反 | 保留明确选择的高级入口 |
| 首屏展示推荐组合，异常时引导处理 | 日常只需看“会议软件选什么”，故障可定位 | 需要识别设备并跟踪状态 | 默认采用，多个候选时由用户确认 |

### 3.2 音频路线

- **Windows**　现成虚拟线缆能快速验证应用兼容性，代价是独立安装驱动。自研驱动能统一品牌，但会额外引入签名、系统升级兼容和卸载维护。首版采用前者。普通扬声器回放或捕获整台电脑的混音均不符合隔离手机声音的目标。
- **Linux**　原生 PipeWire 虚拟源减少中间节点，但覆盖不到原生 PulseAudio 用户。`module-pipe-source` 写入简单，实验出现晚开录音时读到旧声音。首选 Pulse 兼容协议的虚拟输出与重映射源，用有时钟的播放流持续消耗数据，显式控制缓冲与路由。该方案仍须通过第 11 节的晚开录音测试。若某个 PipeWire 版本无法约束路由，优先单独评估[原生虚拟源](https://docs.pipewire.org/page_module_loopback.html)，该组合在通过测试前标为不支持。
- **桌面听写**　将手机“按住”直接翻译为同一快捷键容易导致开关状态反转。每个平台独立申报能做的动作。没有可靠停止能力时只提供手动说明，详见第 8 节。

## 4. 用户看到的操作

### 4.1 首次设置与日常使用

1. 打开 Remote Voice。标题用“桌面接收端”，显示可编辑电脑名称。保留已有名字。全新安装可建议“Windows 电脑”或“Linux 电脑”，不自动发布系统账户名。沿用[已有的个人配对流程](../../mac-app-tauri/README.md#首次使用)，用户点“允许远程语音”后才可出示个人二维码。音频设置不能代为授权。保留现有二维码画面比例和白边，平台文案变长时不压缩二维码。
2. 在连接操作之外显示“虚拟麦克风”。Mac 与 Windows 检测本地设备，Linux 第一次显示“创建 Remote Voice Mic”，说明它会在当前用户的音频服务中新建两个虚拟设备、退出时移除。用户选择“创建并在以后启动时启用”后才保存偏好，失败可重试。拒绝时仍可查看连接或选已有外部路由。
3. Mac 和 Windows 若各自只有一个完整匹配的标准虚拟设备，首次显示推荐组合，用户点“使用此设备”后记住端点。证据不足或有多个候选时展开选择列表。Windows 缺驱动时显示“安装 VB-CABLE 后重新检测”，可打开[厂商页面](https://vb-audio.com/Cable/)。明确告知驱动需要管理员安装并按厂商说明重启。应用不申请提权、不捆绑驱动。Mac 缺 BlackHole 时显示[现有安装说明](../../mac-app-tauri/README.md#首次使用)。
4. 虚拟设备应在手机连接前就能被会议软件枚举。用户在会议软件内选首屏给出的录音端，打开输入电平或试录。手机扫码或选已配对电脑，按住说话，松开停止发送。重启后对同一个已确认的路由自动恢复。
5. 诊断按顺序检查手机是否已连接、是否收到 PCM、输出流是否运行、目标应用选择是否正确。客户端不用电脑物理麦克风，不在后台录音回读，不播放未经用户请求的测试音。

Windows 正常状态示意，第二行可直接用于指导会议软件选择。

```text
办公电脑                              手机已连接
会议软件的麦克风请选择                 CABLE Output
Remote Voice 正在写入                  CABLE Input
手机正在传音                           本次丢弃 0 帧

[二维码]       [连接设置]       [检查音频设备]
```

“检查音频设备”只刷新枚举和状态。“重试音频”只修复当前路由。设置中分开展示“连接”“虚拟麦克风”“听写联动”“后台运行”。高级选择只能使用明确指定的端点，Linux 首版限当前本地 Pulse 服务中可核实的虚拟输出。用户选到无法确认用途的输出时，显示“该设备可能直接外放手机声音”，要求显式确认。没有已知录音端时显示“请在目标应用确认输入”，不猜配对关系。

### 4.2 多电脑与旧客户端

- Android 目录、等待占用、离线、扫码和通知中的通用名称改为“电脑”。保留用户自定义名称、按设备 ID 选择、同名消歧及按服务器隔离的缓存。重名时显示设备 ID 末 6 位辅助区分，内部仍使用完整 ID。v4 没有可靠的平台字段，列表用通用电脑图标，不根据名称猜系统。
- 明确切换时保留 [现有 PTT 同步](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L389)。从 A 切到 B 时 A 收到释放请求，B 同步当前按住状态。撤销目标、当前目标失效或按住期间主动断开时，沿用[既有保护](../dev/PLAN-045-review-connection-and-fn-OUTCOME.md)，不能把同一手势自动转交给另一台电脑。切到后台仍[复位 PTT](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L562)。
- 手机的“已就绪”指已建桥，“正在传输”指本机发音条件成立。在[手机界面](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L224)补充无声排查说明即可。桌面不向手机虚报录音应用状态。支持个人配对的 Android 0.2.2 仍可能显示“Mac”，应能正常配对、切换和传音。更早的客户端仅按原有协议能力验证。

## 5. 代码边界与接口

### 5.1 模块分工

```text
Android ── v4 ── 中继 ── v4 ── RelayClient
                                  ├─ AUDIO ── AudioSink ── 有界 PCM 队列 ── 平台播放流
                                  └─ 连接事件、TALK ── AppController ── 听写动作
                                                          ├─ 音频设备管理、凭据与电源
Tauri WebView ←── app-state / get_state ──────────────────┤
系统托盘      ←── 同一份快照 ──────────────────────────────┘
```

仍在 `mac-app-tauri/` 内开发，保持包名、现有脚本和路径可用。目标名称 `desktop-app/` 可以在并行工作合并后单独迁移，同时更新脚本、构建缓存路径、忽略规则和文档。目录改名不作为功能前置条件。

| 责任 | 复用与新增 |
| --- | --- |
| `protocol.rs`、`relay.rs` | 保留 v4、TLS、心跳、重连和帧解析。只依赖音频接口，移出阻塞的设备创建与音频重试。 |
| `controller.rs` | 持有设置、状态快照和活动连接代号。串行处理连接切换、保存、退出。组装适配器，不在 WebView 判断操作系统。 |
| `audio.rs` | 保留 PCM 转换和 `AudioSink`。新增设备描述、路由管理、限长队列、回调统计与错误事件。 |
| `platform/{macos,windows,linux}/` | 用条件编译隔离系统依赖。提供设备探测、输出流、凭据、听写和电源实现。Linux 额外持有虚拟设备记录。共用的 CPAL 代码留在音频模块。 |
| `tray.rs`、`web/` | 共用状态优先级和操作语义，仅 Mac 执行 Dock 策略。面板使用能力字段决定按钮是否出现，移除固定的 Mac 标题和设备默认值。 |

以下接口为拟定的 Rust 契约，现有 [`AudioSink`](../../mac-app-tauri/src-tauri/src/audio.rs#L27) 的四个方法继续作为网络侧入口。

```rust
trait AudioPlatform {
    fn enumerate(&self) -> Result<Vec<Route>, AudioFault>;
    fn prepare(&self, target: &Target) -> Result<PreparedRoute, AudioFault>;
}

trait CredentialStore {
    fn read(&self, item: Item) -> Result<Option<Secret>, StoreFault>;
    fn write(&self, item: Item, value: &Secret) -> Result<(), StoreFault>;
    fn delete(&self, item: Item) -> Result<(), StoreFault>;
}

trait Dictation {
    fn transition(&self, event: TalkEdge) -> Result<(), ActionFault>;
    fn release(&self) -> Result<(), ActionFault>;
}
```

- `enumerate` 只读。`prepare` 在音频工作线程解析目标、验证端点，按已授权的偏好创建本应用资源。`PreparedRoute` 持有资源句柄和实际名称，分开管理设备与播放流。有线程归属的对象留在创建它们的线程。电源仍沿用 `IdleSleepGuard` 的获取和释放模式。
- 网络线程持有可共享的音频入口。`start` 表示开始本次桥接并提交准备请求，成功只表示请求已接收。`stop` 结束这一桥、废止旧帧，重复调用安全。`feed` 只校验、统计、交付样本。`stats` 返回快照。真实就绪由工作线程在端点匹配且开始回调后发布。
- [现在的 relay](../../mac-app-tauri/src-tauri/src/relay.rs#L703) 把 `start` 成功、`feed` 成功视作恢复，实现时要同步改变。只由音频管理器发布 `Ready/Fault`、调度重试。去掉“收到一帧即清错”路径，避免两套重试同时重建流。
- 每次创建新客户端产生 `connection_id`，每次重桥产生 `bridge_id`，每次换路由或重建流产生 `route_revision`。网络事件带前两项，音频事件再带第三项。旧结果仅回收自己的句柄。关闭时先阻断新输入并使旧代号失效，再停止生产者、清队列、关闭流，最后释放对应设备。状态锁内只更新内存，枚举、系统弹框、进程等待与线程回收均在锁外执行。
- Mac 和 Windows 枚举使用 [CPAL DeviceTrait](https://docs.rs/cpal/0.18.2/cpal/traits/trait.DeviceTrait.html)。验证 ID 跨重启的稳定性。名称用于显示和建议，不能替代失效的已选设备 ID。

### 5.2 桌面命令和快照

沿用 [`get_state` 与 `app-state`](../../mac-app-tauri/web/app.js#L646)。先订阅再拉取，快照带递增 `revision`，页面忽略晚到的旧快照。状态变化即时发布，音量和计数合并到每秒最多 4 次，断开前发布最后一份统计。托盘只响应状态变化。

| 操作（拟定） | 入参与结果 | 用户可见的副作用 |
| --- | --- | --- |
| `list_audio_routes` | 返回 `{catalog_revision, routes[]}`。每项有 `id, label, input_label?, kind, available, needs_confirmation` | 刷新候选列表，不改路由。`id` 是本次目录的不透明令牌。 |
| `save_settings` | 沿用原连接字段，新增 `audio_selection`，取 `recommended / managed / selected`。手选须带目录版本、令牌和必要的确认。返回新快照或结构化错误 | 切换个人与自定义模式保留[停连与授权规则](../../mac-app-tauri/src-tauri/src/controller.rs#L428)。其余连接字段变化按原逻辑重连。只改音频时重开本地流，只改听写时释放旧动作。 |
| `retry_audio` | 无参，返回已受理的快照 | 重新探测当前配置，多次点击合并。不能自动提权、安装驱动、打开远程语音或改变默认设备。 |
| `release_fn`、`request_fn_accessibility` 等 | 保持 Mac 命令，非 Mac 返回 `unsupported` | 前端误调用也不会伪造按键成功。 |
| `get_pairing_payload` | 保留[原有按需生成逻辑](../../mac-app-tauri/src-tauri/src/controller.rs#L530) | 只在用户显式打开二维码时返回，关闭或隐藏窗口时清除页面载荷。 |

旧 `list_audio_devices` 与 `audio_device` 迁移期兼容读取。新旧参数同时出现时优先新字段。目录过期返回 `catalog_changed` 并刷新，不静默换设备。命令只能引用后端枚举项，不接受命令行、模块参数、任意路径或按键脚本。

以下为“手机已连接但驱动缺失”的 [`AppState`](../../mac-app-tauri/src-tauri/src/controller.rs#L45) 扩展示例，省略无关字段。

```json
{
  "revision": 42,
  "status": "bridged",
  "talking": true,
  "fn_held": false,
  "audio_error": "未找到 VB-CABLE，请安装后重新检测",
  "audio": {
    "state": "blocked",
    "code": "device_missing",
    "output_label": null,
    "input_label": null,
    "received_frames": 50,
    "dropped_frames": 50
  },
  "capabilities": {
    "dictation_modes": [],
    "managed_microphone": false,
    "tray": "available",
    "keep_awake": "active"
  }
}
```

`status` 只描述中继，`talking` 只描述收到的 PTT 状态，`fn_held` 只描述本地持有的 Fn。`audio.state` 表示本地输出，过渡期 `audio_error` 从同一错误生成。`received_frames` 计合法到达帧，旧 `audio_frames/audio_bytes` 保留成功入队语义。分别统计未就绪丢弃、溢出、过期和无效帧。已入队后又丢弃的帧不能重复相加推算到达量。电平取输出回调实际消耗的样本，不能声称第三方应用已录到声音。

### 5.3 关键操作顺序

- **连接先于设备就绪**。允许连接 → 异步准备输出，同时连接中继 → 手机建桥 → 若设备尚未就绪，允许同桥短暂排队 → 第一轮回调核对目标 → 输出当前桥未过期帧。没有有效路由时只统计和报错。修复音频不重复连接中继。
- **桥接中改设备**。提交选择 → 后端核对目录版本与确认 → 写配置 → 作废旧路由代号 → 停止旧流并释放本地按键 → 打开新流 → 仅接收新流就绪后的新数据。切换期间不把旧队列交给新设备。若切换时仍在按住，显式确认中应说明当前声音将转向新设备，听写等松开再按。
- **重试期间退出**。关停标志先阻止新的重试和回调发布。取消待办任务，等待工作线程回收。本地音频服务请求建议设置 3 秒超时，超时关闭本轮句柄并保留待核对的所有权记录。不可让退出线程持锁等待回调。下次启动按第 7.3 节核实残留。

## 6. 音频状态与实时行为

### 6.1 设备、连接与说话的生命周期

| 事件 | 本地行为 | 首屏提示 |
| --- | --- | --- |
| 启动或刷新 | 只读检测。按已保存的单独授权准备 Linux 虚拟设备 | `preparing` 检查中，`idle` 已识别但未开流 |
| 开始连接 | 与网络并行预热已确认路由。空队列输出零值，回调启动后才为 `ready` | 显示录音端。等待手机时不显示“正在传音” |
| `PeerOnline` | 新建桥接代号，复用健康流。冷启动时仅保留第 6.2 节允许的短队列 | 网络显示手机已连接，音频另显准备中、可用或故障 |
| `TALK` 开关 | 更新手机状态，按能力执行听写动作，不开关音频设备 | 已按住但没有 PCM 时提示“手机已按住，等待音频” |
| `AUDIO` 到达 | 只接收有效桥上的合法 PCM，按目标格式输出，队列空时补静音 | 按实际收帧和丢弃数据更新 |
| 离桥或进入重连 | 废止本桥、清队列和可清的系统缓冲、释放按键。保留设备和可安全静音的流，不能清空的流关闭后重建 | 等待手机或重连中 |
| 路由消失、音频服务重启 | 停止向失效端点写入、清队列、释放本地按键，保留连接。只恢复已确认路由 | `blocked` 需处理或 `retrying` 自动重试 |
| 主动断开或连接终止 | 关闭流，释放电源和按键。已授权的 Linux 虚拟设备保留至关闭该功能或应用退出，避免会议软件丢失选项 | 已断开，不再接收手机语音 |
| 退出 | 结束所有桥与流，回收本应用拥有的临时设备和后台资源 | 不移除用户安装的虚拟设备 |

`ready` 要求设备匹配、格式通过、后端开启且已完成首次有效回调。设备缺失时允许独立处理连接、配对和排障。主界面同时保留连接错误与音频错误，托盘单行优先级依次为连接终止、音频故障、传音、已桥接、等待手机。

### 6.2 数据与时序

1. [Android 发送格式](../../android-app/app/src/main/java/com/remotevoice/app/AudioStreamService.kt#L752) 为 48,000 Hz、单声道、16 位小端有符号 PCM。每 20 ms 有 960 个样本、1,920 字节，每秒 50 帧。保留 v4 的 65,536 字节协议上限。生产手机按 1,920 字节验收，兼容已有偶数字节 PCM 测试载荷。空帧、奇数字节或超出单次队列容量的音频记异常并整帧丢弃。合法 TALK 仅含单字节 0 或 1，其余不触发按键。
2. [现有队列](../../mac-app-tauri/src-tauri/src/audio.rs#L223) 最多约一秒。新平台拟试用 **200 ms 硬上限**，即 9,600 个单声道样本或 19,200 字节。按样本数和单调时钟双重限长，优先丢弃最旧帧，已消费一部分的帧只丢剩余部分。Mac 在与基准包对照通过后再切换。这是客户端队列上限，无法约束网络和外部应用缓冲。
3. 预热时只为已确认目标且仍有效的桥短暂缓冲。设备缺失、流失败、切换路由时直接丢弃。回调用预分配有界队列，不做文件访问、堆分配、网络等待或 UI 调用。欠载补零，单声道按需复制到左右声道。沿用 [i16、i32、f32 转换](../../mac-app-tauri/src-tauri/src/audio.rs#L301)。首版协商 48 kHz 单声道或双声道，失败给出设置指导，不以错误采样率播放。
4. **不要用 TALK 再过滤一次 PCM。** 手机已在采集端按住才发。异步写入可能导致首帧先于 TALK-on、尾帧晚于 TALK-off。正常松手允许本桥排完未过期的尾音，然后补零。断桥、换路由、用户停止则立即废止旧数据。桌面无法凭 v4 的 TALK-off 分辨普通松手与切换目标，不能承诺远端松手瞬间消除在途帧。
5. 缺少 TALK 仍传音，绝不凭 PCM 合成按键。最近 300 ms 无新 PCM 则电平回零。PTT 仍为开时可提示“未收到新音频”。该时间只用于显示，不能自动转交目标。
6. 音频重试沿用 [5 秒间隔](../../mac-app-tauri/src-tauri/src/relay.rs#L26)，改用工作线程定时器，松手时也能恢复。仅暂时占用、服务重启、回调终止自动重试。枚举变更合并为一次检查。网络重连沿用[现有退避](../../mac-app-tauri/src-tauri/src/relay.rs#L344)。关闭网络自动重连不影响本机音频检查。

### 6.3 可恢复错误

| 稳定错误码 | 原因及用户操作 | 处理边界 |
| --- | --- | --- |
| `device_missing` / `ambiguous_device` | 未找到指定设备或有多个候选，安装、刷新或重新选择 | 保留原选择，禁止自动改到默认扬声器 |
| `format_unsupported` | 提示把指定虚拟设备设为 48 kHz、单声道或双声道 | 修改后重试，不代改系统设置 |
| `device_busy` / `stream_failed` | 关闭独占设备的程序，或等待重建 | 保持桥接，清空旧队列，按限频策略恢复 |
| `service_unavailable` / `module_failed` | 检查用户音频服务、Pulse 兼容层及模块 | 服务重启可重试，缺模块需用户处理 |
| `route_changed` / `ownership_conflict` | 路径被改动或同名设备已存在 | 停止写入并要求确认，不接管他人设备 |
| `store_locked` / `store_unavailable` | 解锁凭据库或恢复系统服务 | 保护已有身份，见第 9 节 |
| `action_denied` / `unsupported` | 缺少听写授权或平台未支持 | 仅停用相关动作，继续传音 |

同一错误按路由代号和错误码去重。恢复只清除对应的错误。日志可含平台、后端、阶段、错误码、计数和耗时，排除原始音频、二维码、密码、身份密钥和凭据库返回值。

## 7. 各平台如何提供麦克风

### 7.1 macOS

继续走 CPAL/CoreAudio。优先恢复上次选中的设备 ID。首次安装只推荐唯一的 BlackHole 2ch，其他通道数或多实例进入手选。已明确配置其他设备的用户按第 9 节迁移。用户在目标应用选择同一个 BlackHole 2ch。缺设备时只引导安装或重新检测。

保持已有的辅助功能授权、手动放下 Fn、菜单栏、Dock 收起恢复和空闲防睡眠。音频故障不能导致反复请求辅助功能。保留 [Mac 菜单栏设计](macos-menu-bar-20261125-overview.md) 的“先有恢复入口才隐藏窗口”规则。

### 7.2 Windows

```text
Android → 中继 → CPAL / WASAPI → CABLE Input（播放端）
                                      ↓ VB-CABLE
录音机、会议、浏览器 ← CABLE Output（录音端）
```

1. 用 WASAPI 枚举已启用的播放端和录音端。普通 VB-CABLE 的 [输入输出方向](https://vb-audio.com/Cable/) 与应用视角相反。提取两个实际显示名分别用于“写入”和“麦克风”。不能把 `CABLE Output` 传给播放 API。
2. 优先按已确认的端点 ID 精确打开，并校验方向。未配置时仅对标准线缆唯一候选给出推荐。厂商描述、播放端和录音端须彼此对应。多线缆 A/B、重名、本地化或已改名导致无法对应时，列出实际名称与区分信息，要求用户确认。无法确认录音端时只能作为高级手选路由，禁止标记完整虚拟线路已验证。按[微软端点 ID 约定](https://learn.microsoft.com/en-us/windows/win32/coreaudio/endpoint-id-strings)整体保存 ID，不解析字符串内部结构。
3. 用共享模式打开指定设备，按第 6 节协商格式。遇到设备禁用、驱动升级或流失效时，先停止写入，刷新端点。原 ID 恢复后重建；ID 变更须重选。系统默认播放设备变化不得改变当前目标。只改变窗口状态不重建音频。
4. UI 分开提示“驱动未安装”“录音端被禁用”“格式不支持”。若应用收帧且输出回调正常，指导用户检查会议软件的麦克风选择、静音、输入电平和系统麦克风权限。不要把麦克风占用状态推断成某个应用正在录音。
5. 首版发布包只含 Remote Voice。驱动由用户单独安装和维护。卸载本应用保留 VB-CABLE 以及它在其他应用中的设置。

### 7.3 Linux

```text
音频工作线程 → libpulse 指定播放流 → rv_<安装标识>（module-null-sink）
                                            ↓ 同一设备的 monitor
会议软件 ← Remote Voice Mic ← rv_<安装标识>_mic（module-remap-source）
```

**选择后端。** 当前 [Cargo.toml](../../mac-app-tauri/src-tauri/Cargo.toml#L18) 使用 CPAL 0.18.2，未启用其可选的 [PulseAudio / PipeWire 功能](https://docs.rs/crate/cpal/0.18.2/features)。即使启用，[该版播放流构造](https://docs.rs/cpal/0.18.2/src/cpal/host/pulseaudio/mod.rs.html#455-467)也没有在调用处显式设置禁止迁移。首版 Linux 使用 Rust 绑定调用 libpulse 异步 API，在同一音频会话内管理模块、固定路由、订阅设备事件。避免将 `pacat` 子进程作为正式播放引擎。原生 PulseAudio 和 [pipewire-pulse 的内建模块](https://docs.pipewire.org/page_pulse_modules.html) 分开验收。

**创建与识别。** 仅访问当前用户本地音频服务。不以 root 运行、不改系统配置、不主动切换系统默认输入输出。首次授权后生成本机随机非秘密安装标识，独立于账号、服务器和配对 ID，限制为小写十六进制。在进程内串行创建，两次启动以用户级单实例锁避免重复管理。人类可读描述用“Remote Voice Mic”，内部名称按安装标识稳定生成。

| 顺序 | 动作与校验 | 失败时的动作 |
| --- | --- | --- |
| 1 | 建立用户音频连接，枚举模块、输出和录音源，核对安装记录，保存本轮服务连接代号 | 连接失败显示服务不可用，不擅自启动另一套声音服务 |
| 2 | 加载 [`module-null-sink`](https://docs.pipewire.org/page_pulse_module_null_sink.html)，设 `sink_name=rv_<id>`、`format=s16le`、`rate=48000`、`channels=1`、`channel_map=mono` | 若同名但所有权不明，停止创建并提示冲突 |
| 3 | 从后端读取该输出对应的 monitor 名。加载 [`module-remap-source`](https://docs.pipewire.org/page_pulse_module_remap_source.html)，`master` 指向该 monitor，命名 `rv_<id>_mic`，使用同一声道映射和可读描述 | 第二步成功而本步失败时，只卸载本轮创建的输出 |
| 4 | 再枚举，检查实际名称、源的上游、所属模块和格式。记录模块索引、类型、名称、安装标识和本轮创建标记。检查设备创建前后默认目标是否被系统自动切换 | 出现隐式改名、上游指向物理麦克风或自动改路由时停止使用，回滚本次新增资源并显示原因 |
| 5 | 连接指定输出，申请 [`PA_STREAM_DONT_MOVE`](https://www.freedesktop.org/software/pulseaudio/doxygen/def_8h.html) 并核对实际目标，收到写回调后先提供静音 | 若无法保证路由，关闭流。该后端通过拔除与改路由实验后才能标记支持 |

播放参数以每帧 1,920 字节起步，`tlength=5760`（60 ms）、`minreq=1920`（20 ms），其余采用后端协商值。记录[实际缓冲参数](https://www.freedesktop.org/software/pulseaudio/doxygen/structpa__buffer__attr.html)与测得延迟。通过写回调按可写量提供音频，空闲补零，不能无限向系统预写。离桥时先暂停提交，清应用队列，再请求[清除播放缓冲](https://www.freedesktop.org/software/pulseaudio/doxygen/stream_8h.html)，等完成后恢复静音。超时则废弃旧流重建。不能用等待旧数据全部播完的操作代替清空。

**资源所有权与故障恢复。**

- 模块创建前写入待创建记录，成功后补齐实际索引和名称。资源名含安装标识，后端支持时在属性中写入本轮创建标记。管理记录只存在当前用户私有目录。系统中已由用户配置的虚拟设备只可显式选用，永不卸载。
- 订阅服务断连、模块销毁、播放流目标变化和录音源上游变化。监测到服务重启即作废索引，重新枚举。严禁单凭过期数字索引卸载模块。路由完整性不明时丢弃后续音频，不给物理设备写入。必须实际验证后端是否尊重禁止移动请求。
- 正常退出、关闭自动创建或切走自管路由时，先停流、再卸载自有录音源、最后卸载自有虚拟输出。用户关闭远程语音只停流，不等同于撤销本地设备授权。若其他应用仍在使用，提示移除设备可能使其改选默认麦克风。
- 异常退出后，新实例取得独占锁再处理遗留设备。只有本地记录、名称、模块类型、上游关系和创建标记都吻合才可复用或清除。证据不足时列出冲突，不自动删除。服务端不回传标记的环境只在创建它的同一会话内自动清理，重启后不确定的残留进入手动处理。
- 会议软件晚于客户端启动、录音中断再打开、应用强退重启、断桥时仍有人录音，都必须验证没有旧声音回放。若系统把其他应用的声音送入虚拟输出，应提示纠正其播放选择。应用不承诺控制第三方软件的重路由策略。

## 8. 听写与按住说话

“按住说话”始终控制手机传音。自动听写只负责向桌面系统或明确支持的工具发送动作。它没有权限改变手机采音和目标。

| 模式 | 按下沿 | 松开沿 | 失去连接、禁用或退出 |
| --- | --- | --- | --- |
| 仅传音（新平台默认） | 正常收帧 | 尾音后静音 | 丢弃待播数据，无按键 |
| Mac 按住 Fn（保留默认） | 已授权且未按下才按下 | 仅释放本应用持有的 Fn | 幂等释放，失败提示用户手动处理 |
| Mac 双击 Fn | 触发一次双击 | 触发一次双击 | 取消过期的排队动作，不猜测系统当前听写开关 |
| Windows / Linux 手动听写 | 用户先自行启动听写 | 手机停止发声，听写界面仍可能打开 | 不声称系统听写已退出 |

保留[手机状态与本地按键分离](../../mac-app-tauri/src-tauri/src/controller.rs#L101)。重复 TALK 不重复执行动作。手动“放下 Fn”后本轮不再自动按下，等松开再按才恢复。确认输出故障后释放按键并暂停本轮联动，修复后等下一次按下。启动预热时可暂存本轮按下意图，仅在同一桥上仍按住且音频已就绪时执行。先松手则取消。无权限只提示一次，授权后下轮生效。双击动作串行执行，过期动作不能影响新桥。

Windows 用户先选对录音输入，将焦点放在文本框，再按 `Win + H`，等系统进入聆听状态后按手机。按[微软说明](https://support.microsoft.com/en-us/accessibility/windows/use-voice-typing-to-talk-instead-of-type-on-your-pc)，此功能依赖在线识别，停止有独立操作。首版不代用户发起，不把再按一次快捷键当作可靠停止。Linux 用户可在自己的语音工具选择 Remote Voice Mic。Wayland 和 X11 首版都无需模拟按键或申请全局输入权限。

后续只有当具体工具提供可验证的开始、停止、状态查询或可持有的按键，并通过失焦、重复事件、断线和用户手动停止测试，才暴露自动模式。状态未知时不执行切换式补偿。此扩展独立发布，不阻塞麦克风功能。

## 9. 配置、凭据与后台运行

### 9.1 配置兼容

**授权与音频互相独立。** 个人模式沿用[首次默认关闭](../../mac-app-tauri/src-tauri/src/config.rs#L58)、[允许与持久化](../../mac-app-tauri/src-tauri/src/controller.rs#L186)、[启动判定](../../mac-app-tauri/src-tauri/src/controller.rs#L1064)和[重置](../../mac-app-tauri/src-tauri/src/controller.rs#L921)。创建 Linux 设备、确认外放风险、打开托盘、修复音频或升级均不能把 `remote_allowed` 变为真。关闭远程语音后重启仍关闭。Android 继续使用[现有扫码分流与单中继 32 台限制](../../android-app/app/src/main/java/com/remotevoice/app/MainActivity.kt#L502)，仅调整平台措辞。

| 数据 | 保存方式与迁移 |
| --- | --- |
| 现有 `config.json`、`history.json` | Mac 保留 [`~/.config/remote-voice`](../../mac-app-tauri/src-tauri/src/config.rs#L94)。Linux 首选既有目录，无旧数据时遵守 XDG 配置目录。Windows 新装使用当前用户 LocalAppData 下的 `Remote Voice`。若检测到旧测试目录，先提示用户是否迁移，不合并两个身份。 |
| 新字段 `audio_route` | 可选对象，含 `version=1`、`kind`、`backend`、`output_id?`、`input_id?`、`display_name?`。`kind` 为推荐、应用自管或明确手选。记录稳定 ID，不存会话目录令牌、模块索引或驱动内部结构。未知版本保留原数据并提示重选。 |
| 老字段 `audio_device` | Mac 唯一匹配的旧 BlackHole 2ch 或明确选择的设备恢复原路由。旧子串只用于给出候选，多个候选不得取第一个。Windows/Linux 的默认“BlackHole”只视为未配置。保留 Mac 可回读的旧设备名称，不能匹配时要求确认。 |
| `dictation_enabled / dictation_mode` | Mac 保留用户关闭、按住、双击设置。新平台缺字段默认关闭，已有不支持的偏好保留但不执行。 |
| Linux 自动创建意愿 | 单独记录授权和安装标识。明确关闭后只清本应用设备。模块运行记录独立于偏好文件。 |
| 连接与配对 | 保留服务器、模式、信任记录、名称、自动重连、允许状态及各自的秘密。个人模式空名沿用[既有短 ID 规则](../../mac-app-tauri/src-tauri/src/controller.rs#L250)，仅将平台前缀改为真实平台。 |

升级先读取和校验，用户实际保存时才写新字段。先构造候选配置，验证并按 [`save_to`](../../mac-app-tauri/src-tauri/src/config.rs#L123) 的同目录临时文件策略持久化，成功后再替换内存状态。Windows 实测现存目标文件的原子替换和文件被占用情形。写失败保留旧配置、旧路由。持久化后设备瞬间消失时显示新选择不可用，不能退回另一设备。若用户正在传音，提示“更换设备会中断本次音频输出”，确认后才切换。

### 9.2 三种凭据分开处理

保留个人配对 `personal-pairing-v1`、自定义模式 `device-identity` 和 `permanent-secret` 三个逻辑条目。对接[个人配对存储](../../mac-app-tauri/src-tauri/src/pairing.rs#L7)和[旧模式存储](../../mac-app-tauri/src-tauri/src/storage.rs#L5)时替换平台访问层。不要把个人配对写成全局密码，音频配置迁移不轮换任何秘密。

| 平台 | 首选 | 不可用时 |
| --- | --- | --- |
| macOS | 保持 Keychain 的服务名和账号 | 兼容现有受限目录里的 `device.json`、`perm.secret` 和 `pairing/perm.secret`。已知锁定时先提示解锁。 |
| Windows | [Credential Manager 通用凭据](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-credwritew)，按当前用户、本机、条目名隔离 | 明确提示无法持久化，不自动生成明文回退文件。写入前检查[字节限制](https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw)，超限不截断。 |
| Linux | [Secret Service](https://specifications.freedesktop.org/secret-service/latest/)，当前用户会话 | 锁定时引导解锁。没有服务的新安装可明确选择本机文件，说明秘密以明文保存在用户目录并需单独保护。目录 0700、文件 0600，创建或校验失败则停止保存。 |

`read` 仅在明确不存在时返回 `Ok(None)`。`Locked / Unavailable / Denied / InvalidData` 必须分开上报。已有安装的存储来源已记录时，来源失效或条目缺失时停止自动创建身份。提示恢复或走现有显式重置。只有确认新安装且无历史条目时才允许初建。删除缺失项幂等，删除被拒绝则不能报告成功。迁移秘密先写新库、读回核对、切换来源，再清理旧副本。失败保留原来源，不打印值。凭据不可用只阻止依赖它的连接或二维码操作，仍可打开设置诊断。

### 9.3 窗口、托盘和电源

- 使用 [Tauri 托盘](https://v2.tauri.app/learn/system-tray/) 提供当前状态、显示主窗口、退出。Mac 按[既有逻辑](../../mac-app-tauri/src-tauri/src/tray.rs#L39)。Windows 创建成功后首次关闭提示“仍在后台运行，可从托盘退出”。Linux 默认关闭退出，最小化可后台运行。只有用户验证托盘菜单能恢复窗口并选中“关闭时收起”后才切换。任何平台托盘不可用时不能把主窗口隐藏到无法找回。
- 再次启动优先激活已有窗口，不再创建第二组虚拟设备或第二条连接。退出菜单、系统退出和正常关窗退出共用幂等关闭逻辑。收起窗口清除二维码，但不中断 PTT。
- 按 [`status_keeps_awake`](../../mac-app-tauri/src-tauri/src/power.rs#L10)，仅在 `connecting / registered / bridged / reconnecting` 持有。`stopped / fatal`、明确关闭和退出时释放。Mac 保持 IOKit，Windows 在同一专用线程使用 [SetThreadExecutionState](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setthreadexecutionstate)，申请 `ES_CONTINUOUS | ES_SYSTEM_REQUIRED`，释放时用 `ES_CONTINUOUS`。不申请屏幕常亮。
- Linux 优先申请 [logind idle 抑制锁](https://systemd.io/INHIBITOR_LOCKS/)，由文件描述符控制生命周期。桌面环境可能有独立空闲策略，分别测量实际结果。禁止用阻断所有睡眠和合盖操作的锁替代。拿不到锁时显示“空闲时可能断开”，不能伪报已防休眠。主动休眠后，唤醒时重新探测音频和连接，遵守自动重连偏好。

## 10. 交付顺序与回退

| 阶段 | 可合并范围 | 必须通过才能推进 |
| --- | --- | --- |
| A 兼容基准 | 固定 Mac 版本、Android 0.2.2、测试中继。补快照、配对两模式、音频时序和假设备测试 | 旧 Mac 在原设置上可运行，关闭状态不被改写，录音基准可复测 |
| B 公共接收端 | 增加能力字段、路由选择、代号和受控重试，替换固定 Mac 界面文案，保留旧命令兼容 | Mac 在旧设置下完成收音、Fn、重连、菜单栏和电源回归 |
| C Linux | 实现 Pulse 后端、模块管理、Secret Service 和窗口降级，交付首个可安装包 | 原生 Pulse 与 pipewire-pulse 各自验收。某环境未过则缩小已验证清单 |
| D Windows | 实现 WASAPI 设备识别、凭据、托盘与电源，交付安装包 | 干净系统、无驱动提示、安装后回录、禁用拔除和重启恢复均通过 |
| E 混合使用 | Android 通用措辞、同名区分、三电脑联测，发布各自的安装与排障说明 | 旧手机、新手机、Mac 升级与两种配对模式均无回归 |
| 后续听写 | 按工具逐个验证新增动作 | 活动状态与停止行为可证明，限制和权限可解释 |

C、D 在 B 后可以独立交付。建议先做已能本机回录的 Linux，Windows 端点识别可以同步验证。以上为后续实现分期，不占用未来计划编号。

### 构建与发布

1. 使用一份前端和锁文件。沿用 [Tauri 基础配置](../../mac-app-tauri/src-tauri/tauri.conf.json#L3)，通用标题改为 Remote Voice。使用 [Tauri 平台覆盖](https://v2.tauri.app/develop/configuration-files/) 设置目标包、依赖和图标。Mac 保持 `com.remotevoice.mac` 与原签名身份，新平台拟用 `com.remotevoice.desktop`。Rust 平台依赖按 [Cargo 条件段](../../mac-app-tauri/src-tauri/Cargo.toml#L32) 隔离。
2. 保留 [`scripts/build-mac.sh`](../../scripts/build-mac.sh)、外部构建目录及既有通用包检查。新增 `scripts/build-linux.sh` 和 `scripts/build-windows.ps1`，原生环境各自构建。扩展 [`scripts/build.sh`](../../scripts/build.sh#L14) 的显式桌面目标，保留已有单端入口。CI 只构建，不自动安装。
3. Windows 在 x64 MSVC 环境构建 [NSIS 安装包](https://v2.tauri.app/distribute/windows-installer/)，验证 WebView2 可用、普通用户安装和卸载。Linux 首发 [Debian 包](https://v2.tauri.app/distribute/debian/)，在最低目标环境构建，对照 [Tauri 前置依赖](https://v2.tauri.app/start/prerequisites/) 和实际链接库检查 WebKitGTK、音频、托盘及密钥服务依赖。验证包在两个目标系统可安装，不以自动启动音频服务解决缺依赖。
4. 每个产物记录版本、提交、系统、架构、依赖版本、签名状态、校验值及第 11 节结果。签名与公证沿用各平台发布流程，测试包明确标注。缺少真机结果的组合列为实验支持。

**回退**　Mac 保留上一稳定安装包与原配置兼容字段，升级前用测试副本演练降级，不更换标识或清空配对。新平台可先停用故障联动，继续用虚拟麦克风。虚拟设备本身不可靠时停止该路由，回退到已验证版本或退出并清理自有设备。卸载默认保留用户配置和配对，另行说明如何主动清除。所有回退均无需修改中继。

## 11. 验收方案

### 11.1 如何测量

先用可重复的合成输入分离网络和音频问题，再用真手机验证手势与实际应用。所有联测使用隔离测试配置，无需生产变更。[个人模式由地址判定](../../mac-app-tauri/src-tauri/src/config.rs#L10)，测试个人配对时通过测试专用依赖注入固定模式和本地端点，参考[现有连接顺序测试](../../mac-app-tauri/src-tauri/src/relay.rs#L990)。只改地址会测到共享模式。正式包不放宽模式识别或证书验证。下列数值为拟定验收目标，实施时把实测值和未通过项一同记录。

- **单元与契约测试**。用假时钟、假音频设备、假凭据库、假按键和电源句柄驱动同一控制器。覆盖重复 start/stop、同名设备、旧回调晚到、锁定与不存在、授权切换、空帧、奇数长度、短帧、队列刚好满和超限。断言停用后无活动句柄，未选设备收到的样本为零。
- **可重复音频测试**。在固定本地中继条件下发送 500 个 20 ms 帧，首尾设置不同的 100 ms 测试音，中段用已知信号。输出设备之外另开录音客户端，先开启录音再发送，结束后继续录 1 秒。记录输入、入队、丢弃、输出样本数和回录波形。关闭录音端自动增益和降噪做基准。无转换时检查连续样本，经过混音或重采样时通过时间对齐与相关峰检查标记，不能强求字节相等。
- **阈值**。无故障的 10 秒本地测试应有 500 帧到达、0 帧队列溢出、首尾标记均出现。每组合做 20 轮启动，其中至少 5 轮从应用冷启动开始，记录打开流到首次回调耗时。已就绪时，本机收帧到虚拟麦克风回录的延迟目标 p95 ≤ 250 ms，使用同一主机单调时钟对齐，独立记录网络段。最后一帧到达后 500 ms 内回录应回到静音基线。首字、尾音和重复播放分别判定，不能只测平均延迟。
- **外部应用与真机**。每个支持组合用系统录音工具和至少一个浏览器会议页面实际选择输入，记录版本和麦克风显示名。用同一 Android 真机连续按住、松开、重复短按、断网恢复。录音工具负责准确测量，会议软件以对端听清、无串音为准。Mac 额外在文本框中验收 Fn 和文字输入。
- **既有工具边界**。可用 [fakephone 的 PCM 发生器](../../server/cmd/fakephone/main.go#L163) 验证兼容测试链路。现有连续发音循环不能证明 PTT、个人扫码、设备切换或真实麦克风输入正确。此类用例必须补测试夹具或用真机。

### 11.2 关键用例

| 编号 | 操作 | 通过条件 |
| --- | --- | --- |
| T01 首次允许 | 全新个人配置先检查音频、重启，再允许并扫描 | 检查不代为允许。允许后扫码、重启恢复、关闭后重启不连。重置仍沿用原配对语义 |
| T02 兼容 | 同一手机分别连 Mac、Windows、Linux；在独立配置下走自定义共享模式 | 两种模式不混用凭据或目录，旧 Mac 无需因桌面改造重新配对 |
| T03 设备缺失 | 无虚拟设备启动，再安装或创建、重试 | 桥接和输出状态分别正确，实际扬声器无手机音频，修复无需重扫 |
| T04 冷启动 | 收到可用提示后马上短按；另测准备中提前按住 | 就绪后首字不丢。未就绪有提示、无无限缓存，过期内容不补播 |
| T05 时序 | 首帧早于 TALK、末帧晚于 TALK、重复开关、只有 PCM | 有效声音不被额外截断，不产生重复按键，不凭音频启动听写 |
| T06 目标隔离 | A、B 同名且均在线，A 说话时显式切 B，再模拟当前目标失效 | 按完整设备 ID 路由。切换后生成的新标记只在 B 出现。失效不自动转交手势 |
| T07 断网与抢占 | 按住时断网，松手后恢复；再测持续按住重桥、占用恢复、禁用自动重连 | 旧队列无重放，Fn 无悬挂。同一目标重桥按手机当前状态恢复。禁用后只响应手动重试 |
| T08 热插拔 | 禁用所选端点、改系统默认播放设备、恢复或重装驱动 | 不外放，不自动切到相似名称，原 ID 可恢复，变更 ID 要求确认 |
| T09 Linux 资源 | 第二模块加载失败、并发启动、模拟服务重启、同名外部模块、强退再开 | 无重复可用源，不卸载外部模块，失效索引不可复用，正常退出仅移除自有设备 |
| T10 晚开录音 | 播放标记 A，间隔 500 ms 静音再打开录音，播放 B。录音关闭再打开重复 | 只检出 B。原生 Pulse 与 pipewire-pulse 分列结果。若残留旧标记，禁止该组合发布 |
| T11 听写与权限 | Mac 拒绝授权、手动放下 Fn、重复 TALK、断线；另两平台仅传音 | Mac 权限失败不影响声音。手动释放不清手机状态。新平台无 Fn 弹窗和隐式按键 |
| T12 窗口与电源 | 托盘有无两种环境下关闭、恢复、退出；测试熄屏、空闲、主动睡眠 | 没有无法恢复的隐藏窗口。可用时仅阻止空闲系统休眠，退出释放。降级明确 |
| T13 凭据与升级 | 旧配置、凭据库锁定、拒绝写入、设备条目损坏、回退旧版 | 不意外生成新身份、不静默写明文、不泄露二维码、保留关闭状态和用户选择 |
| T14 持续运行 | 前后台切换，连续 30 分钟间歇传音并反复切换目标 | 队列不越界、资源计数无持续增长、无旧流夺回路由。记录延迟变化与丢弃原因 |

**发布判定**　任何错投、未经确认的外放、旧语音重放、意外开启远程语音、覆盖用户身份或清理他人设备都阻止受影响组合发布。托盘、听写和电源可按已说明的降级策略交付。测试记录按系统、音频服务、版本、目标应用、用例、实际结果和失败证据存档，不留真实配对码或私人语音。

## 12. 已有实验与待验证事项

[PLAN-051 的扫码与连续连接验证](../dev/PLAN-051-pair-mac-OUTCOME.md)使用过 NullSink 并收到了 101 帧。该结果证明了收帧路径，未经过真实桌面录音端。以下实验从另一侧单独验证 Linux 音频路径。

### 12.1 2027-01-01 Linux 本地实验

实验运行于 Ubuntu 22.04 的独立 PulseAudio 16.1 进程。使用临时 HOME、运行目录、状态目录和私有 Unix 套接字，以 `pulseaudio -n` 跳过默认设备加载，只加载协议和测试模块。每次结束回收进程与临时目录。没有接入真实麦克风、默认扬声器、中继或 Tauri。

| 实验条件 | 观察结果 | 对设计的影响 |
| --- | --- | --- |
| [`module-pipe-source`](https://docs.pipewire.org/page_pulse_module_pipe_source.html)，FIFO，每 20 ms 写 1,920 字节。录音前写入 20 帧标记 | 该轮录音包含全部 20 帧先前写入的标记，合计 400 ms | 直接写管道无法单靠应用队列长度保证晚开录音无旧声音 |
| `module-null-sink` 加 `module-remap-source`，`pacat` 播放，`parec` 回录 | 首次冷启动未匹配到完整信号，预热后可完整匹配。晚开录音的不同缓冲试验仍检出 7 或 8 个完整旧标记帧 | 子进程及音频链路有额外缓冲，实验没有定位到唯一环节。禁止把“能听见”当作延迟通过 |
| 同样两个模块，`libpulse-simple` 直接写，`parec` 回录，重复三次 | 三次均检出完整的 48,000 样本测试信号，未检出完整旧标记帧。首次 150 帧写入耗时约 4.58 秒 | 值得优先实现受控缓冲和连接期预热。首批写入含阻塞，不能当作稳态延迟 |

**第三组复测参数**。单声道 `s16le`、48 kHz。创建 `rv_test` 和以 `rv_test.monitor` 为上游的 `rv_mic`，播放流显式指定 `rv_test`，`tlength=5760`、`minreq=1920`。先连续写 150 帧零，再写 20 帧重复样本 `0x0301` 与 25 帧零。此时启动指定 `rv_mic` 的录音，要求 60 ms 缓冲。接着写 25 帧零、50 帧 440 Hz 正弦测试信号（振幅 8,000）、25 帧零，每次调用写 1,920 字节。关闭写端，等 0.5 秒后停录。按完整帧搜索旧标记，另搜索新信号的完整连续字节串。

这项检验不能排除不足一帧的残留。正式验收需加上短标记相关性检测。FIFO、命令行、原生接口各自的缓存和时序不同，上表只记录各自现象。拟采用的异步 libpulse 实现仍需独立验证。

### 12.2 尚待实测

- Windows 11 上 VB-CABLE 端点识别、协商格式、独占与启停、WebView2 安装、系统语音输入的实际录音来源。
- PipeWire 兼容层的禁止移动、上游重映射、清空缓冲与所有权属性。两类 Linux 后端均要排查暂停录音后重开时的尾音。X11 和 Wayland 各做一次托盘与窗口恢复。
- macOS 从当前版本升级后的许可、凭据、BlackHole 首字、双击与手动放下 Fn。历史结果可参考 [PLAN-045](../dev/PLAN-045-review-connection-and-fn-OUTCOME.md) 和 [PLAN-048](../dev/PLAN-048-mac-prevent-idle-sleep-OUTCOME.md)。
- 混合三电脑的端到端验收，以及第 11 节中所有拟定的性能门槛。上述实验均不构成新平台已经发布的证据。
