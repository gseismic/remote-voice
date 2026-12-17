# PLAN-048 Mac 客户端中继期间阻止系统空闲休眠结果

2026-12-18 03:27（上海），基线 `c28daaf`，对应 [实施计划](PLAN-048-mac-prevent-idle-sleep.md)。

## 结论

Mac 客户端现在在 `connecting` / `registered` / `bridged` / `reconnecting` 状态持有
IOKit `PreventUserIdleSystemSleep` 断言（名称 `Remote Voice relay active`），只阻止
系统空闲睡眠，不申请 `PreventUserIdleDisplaySleep`，屏幕仍可自动熄灭。`stopped` /
`fatal`、手动断开、连接终止与退出应用时释放。新版已构建并安装到 `/Applications/Remote Voice.app`，
验证后保持运行并已重新连接中继。

## 实施记录

| 项目 | 结果 |
| --- | --- |
| 新增模块 | [power.rs](../../mac-app-tauri/src-tauri/src/power.rs)：`status_keeps_awake` 统一判定活跃状态；`IdleSleepGuard` 在 macOS 调用 `IOPMAssertionCreateWithName("PreventUserIdleSystemSleep", level=on, "Remote Voice relay active")`，Drop 时 `IOPMAssertionRelease`；非 macOS 为空实现 |
| 控制器接入 | [controller.rs](../../mac-app-tauri/src-tauri/src/controller.rs) 的 `AppController` 持有 `Mutex<Option<IdleSleepGuard>>`；`update_state` 仅在状态变化后同步断言，避免音频统计高频刷新重复尝试；`shutdown` 与 `Drop` 兜底释放 |
| 模块注册 | [lib.rs](../../mac-app-tauri/src-tauri/src/lib.rs) 增加 `mod power` |
| 文档 | `README.md`、`mac-app-tauri/README.md`、`docs/HANDOFF.md` 说明边界：只阻止系统空闲睡眠、允许熄屏；合盖与手动睡眠仍会断开 |

## 验证

| 项目 | 结果 |
| --- | --- |
| Rust 测试 | `cargo test --locked --offline --release`：34 项全部通过（新增 `power::tests::active_relay_states_keep_system_awake`、`power::tests::assertion_can_be_acquired_and_released`、`controller::tests::idle_sleep_guard_follows_active_relay_status`） |
| 格式检查 | `rustfmt --edition 2021 --check` 对 `power.rs`、`controller.rs` 通过 |
| 前端构建 | `pnpm run build` 与 `node --check web/app.js` 通过 |
| Clippy | 新增/修改文件无告警；全量 `cargo clippy --all-targets -- -D warnings` 仍被既有 `protocol.rs:70` `EventNotify.kind` dead_code 与 `relay.rs:1357` `frames >= 0` 告警阻断（与本次改动无关，未改动） |
| 构建产物 | `scripts/build-mac.sh --build-dir /Volumes/data2609/remote-voice-build` 完成 release 构建并安装；二进制 SHA-256 `7476d0705851705bacf781570313aa1acc85720ba0f157694ae6beb2af373696`，安装包与构建产物一致 |
| 启动验证 | 打开应用后 PID 17875 连接中继成功：服务器日志 `https relay accepted` → `authenticated role=mac` → `mac registered name="MacdeMacBook-Pro" ... password=true`（03:26:15–17）；`pmset -g assertions` 显示 `pid 17875(remote-voice-tauri) ... PreventUserIdleSystemSleep named: "Remote Voice relay active"`，`PreventUserIdleDisplaySleep` 计数为 0 |
| 系统设置对照 | 本机仍保留 `sleep 1`；`pmset -g` 显示 `sleep 1 (sleep prevented by remote-voice-tauri)`，证明断言生效且未修改系统电源设置 |
| 退出释放 | `osascript -e 'tell application "Remote Voice" to quit'` 后进程退出、`PreventUserIdleSystemSleep` 计数归 0、服务器日志 `disconnected role=mac`（03:26:02）；随后重新启动应用并保持运行在线 |

## 注意事项

- 断言只阻止**空闲系统睡眠**；合盖或从 Apple 菜单手动选择睡眠仍会断开中继，这是系统行为。
- 应用仍无登录自启；重启 Mac 后需要手动打开一次 Remote Voice。
- 本次仅改 Mac 客户端；Android 端在 Mac 真正离线（合盖/手动睡眠/退出）时仍按既有逻辑等待上线。
- 构建日志：`/Volumes/data2609/remote-voice-build/build.log`（不在仓库内）。

## 改动文件

- `mac-app-tauri/src-tauri/src/power.rs`：新增 IOKit 空闲睡眠断言模块与单元测试。
- `mac-app-tauri/src-tauri/src/controller.rs`：按连接状态获取/释放断言，`shutdown`/`Drop` 兜底，新增状态生命周期测试。
- `mac-app-tauri/src-tauri/src/lib.rs`：注册 `power` 模块。
- `README.md`、`mac-app-tauri/README.md`、`docs/HANDOFF.md`：行为边界与验证记录。
- `docs/dev/PLAN-048-mac-prevent-idle-sleep.md`、本结果文件、`docs/dev/INDEX.md`。
