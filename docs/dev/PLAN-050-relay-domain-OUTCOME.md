# PLAN-050 公网中继换域名与部署结果

[实施计划](PLAN-050-relay-domain.md) · [代码审查](20270101-0538-REVIEW-fc4dbccc-relay-domain.md)

## 2027-01-01 05:38 发布前验证（上海）

- 新域名 `voice.github.ren`，独立站点、证书及续期配置，保留既有回环端口和专用用户。更新 Android 默认地址、Mac 输入提示与现行操作文档，旧配置保留。未修改中继生产代码或协议。
- Go 1.22.10 的 vet 通过。断线重连测试修复前 50 次失败 5 次，修复后连同密码更新和 HTTP 桥接各 50 次通过。`go test -count=3 -race . ./cmd/... ./internal/...`、`scripts/build-server.sh linux-amd64` 成功。
- Android assembleDebug 和 lintDebug 通过（0 错误、56 警告），testDebugUnitTest 无测试源。Linux 上 pnpm build 和 cargo test --locked --lib 成功（33 项），未打包安装 macOS 应用或向手机推送 APK。
- 尚待发布验证。预检时旧站健康检查 200，新机无现有中继，旧机 SSH 拒绝当前登录，权威 DNS 返回 NXDOMAIN。

## 05:39 域名修订

用户更正为 `voice-lz.github.ren`。初版 51b243e 未上传，已同步修订 [部署说明](../../deploy/voice-lz.github.ren/README.md)、站点、证书、续期、Android 和 Mac 地址。权威 DNS 及目标机解析正确，无冲突 AAAA。采用项目现有目录约定和专用用户。

用户确认旧机已不适用，使用新机 HTTPS 和独立空库。新域名下 Go vet、race、Linux 构建、Mac 前端构建、Android 构建及 lint 再次通过。
