# PLAN-046 公网中继迁移结果

2026-12-14 04:15（上海），基线 `069747d9`，对应 [实施计划](PLAN-046-deploy-new-server.md)。
部署提交 `069747d9` 的已提交工作树，未改动协议与客户端代码。

## 结论

`https://voice.gpt60.com` 已在 `38.76.180.162` 上线：Nginx 443（Let's Encrypt）→ `127.0.0.1:19432`
→ Go 中继；`server/data/devices.json` 从旧机原样迁移（服务器密码哈希与 Mac 登记不变），
客户端无需重新配对。旧机 `118.193.40.160` 未改动，仍在运行，可作回滚。

## 与计划的偏差（目录与运行身份）

用户最初建议 `/root/services.agent` + root 运行；实施前核对发现：

- `/root/services.agent` 是空目录，`api.gpt60.com` 的实际仓库在 `/opt/services.agent`（`gpt60` 用户所有），同名易混淆；
- 该机已有正确范例 `gpt60.service`：专用用户 + `NoNewPrivileges` + `UMask=0077`。

经用户同意，改为 `/opt/remote-voice` + 无登录系统用户 `remote-voice`。其余按计划执行。

## 实施记录

| 步骤 | 结果 |
| --- | --- |
| 一致性 | 开发机 `HEAD == origin/main == 069747d9`，工作区仅本计划文件未跟踪；`go vet . ./cmd/... ./internal/...` 与 `go test -race . ./cmd/... ./internal/...` 通过 |
| 构建 | `scripts/build-server.sh linux-amd64` → `server/dist/server-linux-amd64`，静态链接，SHA-256 `bd60896bdd060060b205d76694397336a8af54c5ccb6a63557ace601a91d5297` |
| 上传 | `git archive HEAD server deploy`（31 项，不含 `.git`、历史与 `server/data/`），tar.gz SHA-256 `2c67dff60ab708b70c81309b91b2adbdb48857e5ca19dcfc43266dd68b603e84`；`scp` 上传后服务器侧哈希一致，解包至 `/opt/remote-voice` |
| 数据迁移 | 旧机 `devices.json` 经 SSH 管道直写新机，前后 SHA-256 同为 `c6ec16594a462710dca4b1dd9414004e00c5c1b48d1145e9ab9940132e8fd9af`；`version=2`、`devices=1`、`password_hash` 存在、设备 `mac-007c0baeba3df05cec9a2170e0a43b46`；权限 `remote-voice:remote-voice 600`（目录 700） |
| systemd | `remote-voice-server.service`（User=remote-voice）`enable --now` 成功；`ss` 确认仅 `127.0.0.1:9432` 与 `127.0.0.1:19432`；数据目录自动生成自签 `cert.pem/key.pem` 0600 |
| Nginx | 站点 `/etc/nginx/sites-available/voice.gpt60.com.conf` 与仓库 `nginx.conf` 字节一致；ACME webroot `/var/lib/letsencrypt-remote-voice`；续期 hook `/etc/letsencrypt/renewal-hooks/deploy/remote-voice-reload-nginx.sh` |
| 证书 | `certbot certonly --webroot` 签发 `voice.gpt60.com`（RSA，到期 2027-03-13）；`certbot renew --dry-run` 两个证书均成功 |

## 验证证据

| 项目 | 结果 |
| --- | --- |
| 健康检查 | `curl https://voice.gpt60.com/healthz` → `remote-voice ok` |
| HTTP 跳转 | `http://voice.gpt60.com/healthz` → `301 https://voice.gpt60.com/healthz` |
| TLS | `openssl s_client -servername voice.gpt60.com -verify_return_error` → 证书 `CN=voice.gpt60.com`、签发 `Let's Encrypt`、`Verify return code: 0 (ok)` |
| 升级入口 | `GET /relay` + `Upgrade: remote-voice` → `HTTP/1.1 101 Switching Protocols`（curl 3s 超时为隧保持，符合预期） |
| 其他路径 | `https://voice.gpt60.com/nope` → `404` |
| 真实身份认证 | 用本机 Keychain 中的设备身份经公网 HTTPS 连接：日志 `https relay accepted` → `mac authed device=mac-007c0baeba3df05cec9a2170e0a43b46` → `mac registered name="MacdeMacBook-Pro" password=false`；随后 PING/PONG（0x06）返回，测试后断开 |
| 登记未被改写 | 上述 REGISTER 未带密码，`devices.json` 哈希前后一致 |
| 续期 | `certbot renew --dry-run`：`api.gpt60.com` 与 `voice.gpt60.com` 均 `success` |

## 文档修正

- 该机 certbot 版本为 **1.21**，`certbot renew --dry-run --run-deploy-hooks` 会报
  `unrecognized arguments`；deploy hook 默认自动执行。原 README 命令已按实际版本修正。
- 发布流程改为 `git archive` + `scp`（不在生产机 `git clone`），并明确禁止覆盖 `server/data/`、禁止对 443 站点点开 http2。

## 改动文件

- `deploy/voice.gpt60.com/README.md`：改写为当前生产（38.76.180.162、`/opt/remote-voice`、systemd 单元、两阶段签发、验证与回滚）。
- `deploy/voice.gpt60.com/remote-voice-server.conf` → `remote-voice-server.service`：由 drop-in 改为完整单元（`git mv`）。
- `deploy/voice.gpt60.com/nginx.conf`：内容与线上一致，未改。
- `docs/HANDOFF.md`：新增 PLAN-046 摘要；部署机备忘改为新机 + 旧机回滚；遗留问题更新；本机环境标注 macOS 部署。
- `docs/dev/PLAN-046-deploy-new-server.md`、本结果文件、`docs/dev/INDEX.md`。

## 后续

1. Mac App 点一次重连（或重启）由用户侧确认；Android 真机复测 PTT → BlackHole。
2. 新 Mac 登记必须经 `ssh -N -L 19432:127.0.0.1:9432 root@38.76.180.162`。
3. 确认稳定后再决定旧机 `118.193.40.160` 是否停用。

## 客户端切换（04:06，用户确认后执行）

部署验证时发现 Mac App 仍持有迁移前建立的到旧机 `118.193.40.160:443` 的长连接，旧机日志显示
手机桥接处于空闲（近 15 分钟无流量）。经用户确认后重启 Mac App：

- Mac App（PID 43712）新连接为 `198.18.198.113 → 38.76.180.162:443`；新机日志
  `mac authed` → `mac registered ... password=true`，`devices.json` 未被改写（mtime 仍 03:49，
  `password_hash` 与旧机逐字一致）。
- 手机随旧桥接断开自动重连到新机：`phone logged in` → `bridged ... ↔ mac="MacdeMacBook-Pro"`，
  同一窗口 `stats role=phone audio_frames=88 audio_bytes=168960`，说明音频已在新链路上传输。
- 旧机侧来自本 Mac 的连接数归零；旧机日志仅有手机发现目标不在线的重连记录。
- 仍待人工确认：Mac 端 BlackHole 实际出声与手机按住说话的完整 PTT 闭环（服务器侧已见音频帧）。
