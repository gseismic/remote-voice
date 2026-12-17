# PLAN-048 Mac 客户端中继期间阻止系统空闲休眠

- 日期 2026-12-18（Asia/Shanghai）
- 基线 `c28daaf`

## 背景与目标

Mac 本机电源设置为空闲 1 分钟进入系统睡眠（`pmset -g custom`：`sleep 1`）。Mac 客户端
只在手机建桥后由 BlackHole 音频输出上下文顺带持有防休眠断言；手机断开或尚未连接时
断言释放，系统很快进入睡眠，中继连接被服务器读超时断开，Android 只能持续重试并显示
等待/转圈。

目标：只要用户在 Mac 客户端发起并保持中继连接（`connecting` / `registered` /
`bridged` / `reconnecting`，即自动重连仍会继续的状态），客户端就持有 macOS
`PreventUserIdleSystemSleep` 电源断言，允许显示器照常休眠，但系统不因空闲进入睡眠。
用户主动断开、连接终止（`stopped` / `fatal`）、退出应用时释放断言。真正合盖或手动
选择睡眠仍由系统决定，不在本计划范围。

## 方案

1. 新增 `mac-app-tauri/src-tauri/src/power.rs`：封装空闲睡眠断言。
   - macOS 通过 IOKit `IOPMAssertionCreateWithName` 创建
     `PreventUserIdleSystemSleep` 断言（level=on），名称标明 Remote Voice；
     `IOPMAssertionRelease` 在 RAII 守卫 Drop 时释放。不申请
     `PreventUserIdleDisplaySleep`，因此屏幕仍可自动熄灭。
   - 提供纯函数 `status_keeps_awake(status)` 统一判定哪些连接状态需要保持唤醒。
   - 非 macOS 平台空实现，保持现有跨平台编译与测试。
   - 断言创建失败不阻断中继连接，仅记录到 stderr；下次状态变化再重试。
2. `controller.rs` 在 `AppController` 中持有 `Mutex<Option<IdleSleepGuard>>`，在
   `update_state` 状态提交后按最新 `status` 同步断言：需要时获取，不需要时释放；
   `shutdown` 与 `Drop` 兜底释放。覆盖启动自动连接、保存设置重连、证书重连、
   手机上下线、重连退避、手动断开、致命错误与退出。
3. 文档与验证：
   - 更新 `mac-app-tauri/README.md`、`README.md` 与 `docs/HANDOFF.md` 说明行为边界
     （仅阻止系统空闲睡眠，允许熄屏；断开/退出释放；合盖/手动睡眠仍会断开）。
   - Rust 单元测试覆盖状态判定与断言获取/释放；运行 `cargo test`、`cargo clippy`
     与 `cargo fmt --check`（仅检查/格式化改动文件）、`pnpm run build`。
   - 用 `scripts/build-mac.sh --build-dir /Volumes/data2609/remote-voice-build` 构建
     并安装新版；确认应用运行连接后 `pmset -g assertions` 出现
     `PreventUserIdleSystemSleep`，断开或退出后消失。
   - 记录 PLAN-048 结果文件并更新 `docs/dev/INDEX.md`，中文提交并推送。

## 自查

1. 断言生命周期必须覆盖“已连接但手机未上线”的等待态，这正是本次 Mac 睡眠的直接
   触发点；同时避免在 `stopped`/`fatal` 残留断言导致用户主动断开后仍无法休眠。
2. `update_state` 在状态锁外同步断言，避免与状态更新、Tray 刷新和退出流程形成锁顺序
   问题；`shutdown` 先解绑界面再停止客户端，Drop 兜底，确保退出不泄漏 IOKit 断言。
3. 不使用 `PreventUserIdleDisplaySleep`，屏幕可正常熄屏；断言失败只降级记录，不能
   影响中继连接、Fn 注入或音频链路。
