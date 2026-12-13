# PLAN-046 公网中继迁移到 38.76.180.162

2026-12-14 03:55（上海），基线 `069747d9`。范围为部署运维与部署文档，不改协议、不改客户端代码。

## 背景与目标

- 既存部署在 `ubuntu@118.193.40.160`（[HANDOFF](../HANDOFF.md#L79)、[PLAN-033](PLAN-033-public-https-scan-to-connect-OUTCOME.md)），`voice.gpt60.com` 的 A 记录现已改为 `38.76.180.162`（`dig @8.8.8.8` 与 `@1.1.1.1` 均返回新地址）。
- 新机 `root@38.76.180.162`：Ubuntu 22.04.5、x86_64、nginx 1.18.0、certbot 1.21.0，80/443 已由 `api.gpt60.com` 使用（`/etc/nginx/sites-available/gpt60-https.conf`，服务 `gpt60.service`，用户 `gpt60`）。**该机没有 `ubuntu` 用户**。
- 目标：新机按同一套 v4 中继方案上线 `https://voice.gpt60.com`，保留既有服务器密码与 Mac 登记，旧机原样保留作回滚。

## 目录与运行身份（与用户最初设想不同的地方）

- 目录选 `/opt/remote-voice`：`/root/services.agent` 是空目录，而 `api.gpt60.com` 的实际仓库是 `/opt/services.agent`（`gpt60` 用户所有）。同机第二套服务放 `/opt` 下独立目录，避免与另一个项目的仓库同名混淆。
- 服务身份选无登录系统用户 `remote-voice`：与本机 `gpt60.service` 的既有做法一致；进程只持有 127.0.0.1 端口，数据目录 0700，systemd 单元加 `NoNewPrivileges`、`PrivateTmp`、`ProtectSystem=strict` 与 `ReadWritePaths`。
- 目录内结构沿用仓库约定：`server/server-linux` + `server/data/`，`WorkingDirectory` 为 `server/`。

## 实施步骤

1. **一致性**：本地 `HEAD == origin/main == 069747d9`、工作区干净；`server/` 下 `go vet` 与 `go test -race . ./cmd/... ./internal/...` 通过（`go test ./...` 会扫到未入库的 `server/data/plan-031/blackhole-meter.c`，见 PLAN-045 记录，保持原样）。
2. **构建与上传**：`scripts/build-server.sh linux-amd64` 交叉编译；用 `git archive HEAD server deploy` 导出**已提交工作树**（**不含 `.git` 与任何历史**，不含被忽略的 `server/data/`），以 `scp` 上传到 `/opt/remote-voice` 解包；**不在服务器上 `git clone`**，避免把历史与历史中的敏感信息带上生产机。目标不是 Git 仓库，按复制上传处理，来源 commit 记入结果文件。
3. **数据迁移**：把旧机 `/home/ubuntu/services/server/data/devices.json` 经 SSH 管道直接写入新机 `server/data/devices.json`（目录 0700、文件 0600）。该文件含 `password_hash` 与唯一 Mac 登记 `mac-007c0baeba3df05cec9a2170e0a43b46`，迁移后 Mac 与手机无需重新配对。不迁移旧机自签证书：HTTPS 模式不依赖 TOFU，9432 仅回环。
4. **systemd**：`/etc/systemd/system/remote-voice-server.service`，`User=remote-voice`，`ExecStart=/opt/remote-voice/server/server-linux -addr 127.0.0.1:9432 -http-addr 127.0.0.1:19432 -data ./data`，`UMask=0077`，`Restart=on-failure`，`enable --now`。
5. **Nginx 两阶段启用**：先只装 80 端口 + ACME webroot（`/var/lib/letsencrypt-remote-voice`，与既有站点隔离）→ `certbot certonly --webroot` 签发 `voice.gpt60.com` → 再装完整 443 站点（`/relay` 升级转发、`/healthz`、`/` 跳健康检查，其余 404）。安装续期 deploy-hook 重载 Nginx。**不给该 server 块开 http2**（`Upgrade` 不走 h2）。
6. **验证**：`/healthz` 200、80→443 301、`openssl` 证书链与主机名通过、`Upgrade: remote-voice` 返回 101、`certbot renew --dry-run --run-deploy-hooks` 通过、服务日志确认 Mac 重连认证与 LIST，记录二进制 SHA-256。
7. **回滚**：旧机保留全套服务与证书；新机停用站点链接并 `systemctl disable --now remote-voice-server`，DNS 切回旧机即可。
8. **文档**：更新 `deploy/voice.gpt60.com/README.md` 与 `remote-voice-server.conf` 到新机路径；HANDOFF 部署机备忘改写；INDEX 追加本计划与结果文件。

## 实施前自查

- 与既有站点隔离：`server_name voice.gpt60.com` 独立 server 块、独立 ACME webroot、独立证书名；不改 `gpt60-https.conf` 与 `api.gpt60.com` 证书。80/443 端口共用不冲突。
- 端口暴露面：新机只对外开放 80/443；9432（原生 TLS）与 19432（回环 HTTP）均绑 127.0.0.1。**新增 Mac 必须经 SSH 隧道登记**（`-L 19432:127.0.0.1:9432`，README 已写），本次已登记设备不受影响。
- 代理约定核对 [http_relay.go](../../server/internal/server/http_relay.go#L24)：处理端要求来源为回环、`X-Real-IP` 合法、`Origin` 为空、`Upgrade: remote-voice` 且 `Connection: upgrade`。Nginx 配置逐条满足；`proxy_read_timeout 60s` 大于客户端 10s PING。
- 数据安全：`devices.json` 只做管道传输，不落本地磁盘、不打印内容、不入库；新机目录 0700 / 文件 0600，服务以 `remote-voice` 用户运行。
- 回滚面：DNS 已切新机，旧机当前无流量；若不改旧机，回滚只需 DNS 与旧机服务（仍在运行）。本轮**不停止、不改动旧机**。
