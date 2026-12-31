# PLAN-050 公网中继换域名与部署结果

[实施计划](PLAN-050-relay-domain.md) · [代码审查](20270101-0538-REVIEW-fc4dbccc-relay-domain.md)

## 结论

已上线 [https://voice-lz.github.ren](https://voice-lz.github.ren/healthz)。正式服务使用独立空库，登记前公网连接会拒绝未知 Mac。后续在真实 Mac 上先走 [SSH 隧道登记](../../deploy/voice-lz.github.ren/README.md#登记-mac)，随后连接新域名并用手机扫新二维码。未安装或操作用户的真实客户端。

## 2027-01-01 05:38 发布前验证（上海）

- 新域名 `voice.github.ren`，独立站点、证书及续期配置，保留既有回环端口和专用用户。更新 Android 默认地址、Mac 输入提示与现行操作文档，旧配置保留。未修改中继生产代码或协议。
- Go 1.22.10 的 vet 通过。断线重连测试修复前 50 次失败 5 次，修复后连同密码更新和 HTTP 桥接各 50 次通过。`go test -count=3 -race . ./cmd/... ./internal/...`、`scripts/build-server.sh linux-amd64` 成功。
- Android assembleDebug 和 lintDebug 通过（0 错误、56 警告），testDebugUnitTest 无测试源。Linux 上 pnpm build 和 cargo test --locked --lib 成功（33 项），未打包安装 macOS 应用或向手机推送 APK。
- 尚待发布验证。预检时旧站健康检查 200，新机无现有中继，旧机 SSH 拒绝当前登录，权威 DNS 返回 NXDOMAIN。

## 05:39 域名修订

用户更正为 `voice-lz.github.ren`。初版 51b243e 未上传，已同步修订 [部署说明](../../deploy/voice-lz.github.ren/README.md)、站点、证书、续期、Android 和 Mac 地址。权威 DNS 及目标机解析正确，无冲突 AAAA。采用项目现有目录约定和专用用户。

用户确认旧机已不适用，使用新机 HTTPS 和独立空库。新域名下 Go vet、race、Linux 构建、Mac 前端构建、Android 构建及 lint 再次通过。

## 05:41–05:44 上线与验证

- 发布前 HEAD 与 origin/main 均为 `093cadd8cec5ca53b74920efcb6b4c276fd74307`，工作区干净。Go 构建元数据记录同一提交且 `vcs.modified=false`。仅从该版本上传 `server/` 和 `deploy/voice-lz.github.ren/` 共 21 个文件及独立二进制。目标无 Git 仓库，逐文件 SHA-256 校验通过，已装单元、站点及 hook 与提交逐字节一致。
- 归档 SHA-256 为 `295c58d81fcda0cf73970973a0e631dbc69249137dfbec0b2cfa5e65ab36ec5e`，Linux amd64 中继为 `e8c0af12bc5b979a463b829fc9bb32b447f544c31bd7c5accceadab56fdd04b6`。
- Ubuntu 22.04.5，Nginx 1.18.0，Certbot 1.21。先配置独立 HTTP 站点，从公网取回 ACME 测试文件，再签发证书、启用 HTTPS 和续期 hook。每次重载前 nginx -t 均通过。Let's Encrypt 证书主机名和链验证通过，有效期至 2027-03-31 20:42:56 UTC。
- 05:42:06–09，临时单元 `rv050-check` 用同一二进制和隔离的 `/run/rv050-check` 数据运行。日志依次为 `https relay accepted`、`mac authed`、`mac registered`、`bridged role=phone`。两个模拟客户端均通过公网 TLS 1.3、HTTP/1.1 101 和协议 v4 认证，PING/PONG、LIST、PTT 开关、1920 字节模拟音频原样转发和断线通知均通过。随后停止临时实例并清理临时库。
- 05:42:29 启用正式 `remote-voice-server.service`，开机自启，进程属主 `remote-voice`，仅监听 `127.0.0.1:9432` 和 `127.0.0.1:19432`。数据目录 0700，回环证书和密钥 0600。公网 HTTP 301 跳转新站，HTTPS 的 `/`、`/healthz` 返回 200 和 `remote-voice ok`，其他路径 404。`/relay` 返回 101 后，未登记模拟 Mac 按预期收到 `invalid-device`，没有创建正式 devices.json。
- 用本地 29432 经 SSH 转发至目标回环 9432，实测 TLS 证书与服务器本地证书一致。曾在 19432 保存旧机指纹的 Mac 可改用 29432 作为隧道本地端口，并在应用内对应填 `127.0.0.1:29432`。
- 已在 Android 编译后的 ConfigParser 上验证示例 rvh 配对码与手填新地址均指向 HTTPS 443，设备 ID 和名称保留。APK 内只有新域名，SHA-256 为 `d602d70a837a5ea8865921377d03cf102fefa2697b5886496f3871573e9de7c1`。Mac 前端构建产物已确认包含新地址。
- 若需撤下首次部署，参照[验收和回退](../../deploy/voice-lz.github.ren/README.md#验收和回退)仅停用新站和本服务，保留数据与证书。旧机不作为回退目标。

## 2027-01-01 05:48 最终复核（上海）

- 仅针对新站的 `certbot renew --dry-run --cert-name voice-lz.github.ren` 成功，certbot.timer 运行中。使用匹配的 RENEWED_LINEAGE 单独执行续期 hook，nginx -t、reload 及随后的公网健康检查均通过。
- 续期演练结束后再次核对 21 个文件及二进制校验和，正式服务、Nginx 和定时器均 active，HTTPS 返回 200。未留临时测试库或上传包，正式库仍待真实 Mac 登记。最终文档提交不改变已部署文件。
