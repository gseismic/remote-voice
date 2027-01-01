# PLAN-058 Linux 和 Windows 原生音频实施结果

2027-01-01 08:28（上海） · [计划](PLAN-058-native-audio.md) · 基于 `8b2eca9`

- [Linux 资源管理](../../mac-app-tauri/src-tauri/src/audio/linux.rs) 与 [libpulse 绑定](../../mac-app-tauri/src-tauri/src/audio/pulse.c) 以本地套接字、非 root、禁止自动启动为边界。先授权再创建，记录安装标识和当次标记，文件锁排除重复管理。模块会话与播放会话分开，核实服务标识、模块索引、实际端点、标记和上游。写回调定向送音，禁止迁移；离桥关闭旧流。正常退出核验模块后逆序清理。
- [Windows 目录](../../mac-app-tauri/src-tauri/src/audio/routes.rs) 按 CPAL 的 WASAPI 方向枚举，标准 VB-CABLE 双端具备厂商和唯一名称证据才推荐，两端 ID 分开保存。已确认的输入消失时停止恢复。自定义输出走二次确认。新平台准备与播放均限 9600 样本，Mac 上限不变。
- 一审检查创建与退出，二审修复服务失效后继续引用旧租约、未确认时自动选择设备和未区分两端名称的问题。[控制器](../../mac-app-tauri/src-tauri/src/controller.rs) 区分创建意愿和远程语音授权；切换失败保留旧设置。
- Linux 本机 `pnpm build`、`cargo build --locked --offline`、C 编译检查与差异检查通过。隔离 PulseAudio 的临时 C 夹具用零样本验证 libpulse 回调。未固定默认源时保护分支回滚。仅对测试服务固定原有默认端点后，创建、定向播放（120 次写回调）、停止、回收通过，最终只余原有 1 个输出、1 个录音源和 2 个模块。未更改真实默认声卡。该夹具未穿过完整 Rust 页面和手机链路。
- 待验收原生 Pulse 的传音、晚开录音、默认设备切换、崩溃残留、pipewire-pulse 兼容性。异常残留只报冲突，不按旧索引强删。Windows 仅源码审查，仍需原生编译、驱动安装、换名、拔除和双端实录。未执行其他机器测试。本步只提交音频，不代表 C、D 完整交付。
