# PLAN-056 公共接收端能力与快照结果

2027-01-01 08:08（上海） · [计划](PLAN-056-desktop-capabilities.md) · 上一步 `8de0dd2`

- [控制器](../../mac-app-tauri/src-tauri/src/controller.rs) 对变化中的状态分配版本号，新增平台能力、实际菜单栏创建结果及防休眠断言状态。注册名依平台生成，空名后缀和原标识保留。[前端](../../mac-app-tauri/web/app.js) 过滤过期响应、按能力隐藏 Fn，显示真实队列溢出计数和资源失败提示；[窗口](../../mac-app-tauri/src-tauri/tauri.conf.json)和页面改为“桌面接收端”。
- [配置](../../mac-app-tauri/src-tauri/src/config.rs) 只在 Mac 默认开启听写，其他平台保留已有选择但不执行。三项 Fn 命令拒绝无能力调用，[单测](../../mac-app-tauri/src-tauri/src/keyinject.rs) 不再向当前窗口发送系统按键。
- [旧输出](../../mac-app-tauri/src-tauri/src/audio.rs) 按唯一全名匹配。Mac 缺省 BlackHole 只映射到 BlackHole 2ch。过渡期拒绝子串、重名、空值和非 Mac 的缺省 BlackHole。目录稳定 ID、手动确认、工作线程及受控重试仍待后续。

## 审查和检查

第一轮核对按键与状态锁、配置失败路径和电源资源。Linux 旧测试要求空实现也持有断言，已修正为按实际平台校验资源和快照，Mac 继续验证真实 IOKit。第二轮核对下拉框无选择不默认落到首个扬声器，版本相等时可以本地刷新，不支持联动时隐藏字段不覆盖已有配置。旧版前端命令仍保留。

`cargo test --locked --lib` 在 Linux 通过 48 项、实体 Mac 通过 49 项，各跳过单独运行的跨语言基准。`pnpm build` 与 `git diff --check` 通过。已有 EventNotify.kind 未读取警告。未覆盖用户的正式包。依照用户调整，完整 WebView、真机矩阵不在本次执行。复测时先订阅再延迟返回旧 get_state，验证断开状态不回跳；检查 Mac 授权操作、非 Mac 无 Fn 和窗口恢复，再按[设计 §11](../design/desktop-20270101-cross-platform.md#11-验收方案)测 T01、T03、T11、T12。
