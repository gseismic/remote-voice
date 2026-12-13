# voice.gpt60.com 部署（38.76.180.162）

本文件描述**当前生产部署**。历史部署机 `118.193.40.160` 保持原样，仅作回滚（见文末）。

## 拓扑

```
公网客户端 ── HTTPS 443 ──> Nginx（Let's Encrypt 证书）
                               └─ GET /relay + Upgrade: remote-voice
                                    └─> 127.0.0.1:19432（Go HTTP 入口）
                                         └─> 中继会话（v4 协议）
原生 TLS 入口 127.0.0.1:9432 ── 仅经 SSH 隧道，用于登记新 Mac
```

- 主机：Ubuntu 22.04.5 / x86_64，Nginx 1.18.0，Certbot 1.21.0，80/443 与 `api.gpt60.com` 共用。
- 源码与二进制：`/opt/remote-voice/`（`server/` + `deploy/`，`root:root`，不随仓库同步 `server/data/`）。
- 运行身份：系统用户 `remote-voice`（`nologin`、无 sudo）；数据目录 `/opt/remote-voice/server/data`（`remote-voice:remote-voice`，`0700`）。
- systemd：`remote-voice-server.service`，`Restart=on-failure`，`UMask=0077`、`NoNewPrivileges`、`ProtectSystem=strict` + `ReadWritePaths`。
- 服务器密码与已登记 Mac 存于 `server/data/devices.json`（`password_hash` + 设备凭据摘要），**升级时保留该目录**。

## 首次/重建部署

1. 建运行用户与目录，装源码与二进制（**在开发机执行 scp 上传，不在服务器 `git clone`**，避免把 Git 历史带到生产机）：

   ```sh
   # 开发机（仓库根目录，确认 HEAD 已提交并 push）
   scripts/build-server.sh linux-amd64
   git archive --format=tar.gz --output=/tmp/remote-voice.tar.gz HEAD server deploy
   scp /tmp/remote-voice.tar.gz server/dist/server-linux-amd64 root@38.76.180.162:/root/

   # 服务器
   id -u remote-voice >/dev/null 2>&1 || useradd --system --no-create-home --home-dir /opt/remote-voice --shell /usr/sbin/nologin remote-voice
   mkdir -p /opt/remote-voice
   tar -xzf /root/remote-voice.tar.gz -C /opt/remote-voice
   install -m 755 /root/server-linux-amd64 /opt/remote-voice/server/server-linux
   chown -R root:root /opt/remote-voice
   install -d -m 700 -o remote-voice -g remote-voice /opt/remote-voice/server/data
   rm -f /root/remote-voice.tar.gz /root/server-linux-amd64
   ```

   迁移既有登记（旧机 → 新机，只传数据、不落开发机磁盘）：

   ```sh
   ssh ubuntu@118.193.40.160 'sudo cat /home/ubuntu/services/server/data/devices.json' \
     | ssh root@38.76.180.162 'umask 077; cat > /opt/remote-voice/server/data/devices.json
         chown remote-voice:remote-voice /opt/remote-voice/server/data/devices.json
         chmod 600 /opt/remote-voice/server/data/devices.json'
   ```

2. 安装 systemd 单元并启动：

   ```sh
   scp deploy/voice.gpt60.com/remote-voice-server.service root@38.76.180.162:/root/
   ssh root@38.76.180.162 'install -m 644 /root/remote-voice-server.service /etc/systemd/system/remote-voice-server.service \
     && rm /root/remote-voice-server.service \
     && systemctl daemon-reload && systemctl enable --now remote-voice-server'
   journalctl -u remote-voice-server -n 20   # 启动横幅 + 两个回环监听
   ```

3. Nginx 两阶段启用（先 80 端口签发证书，再启用 443）：

   ```sh
   ssh root@38.76.180.162
   D=/opt/remote-voice/deploy/voice.gpt60.com
   install -d -m 755 /var/lib/letsencrypt-remote-voice/.well-known/acme-challenge
   # 只装证书签发前的 80 端口部分（nginx.conf 中「证书签发后启用」之前）
   sed '/^# 证书签发后启用/,$d' "$D/nginx.conf" > /etc/nginx/sites-available/voice.gpt60.com.conf
   ln -sfn ../sites-available/voice.gpt60.com.conf /etc/nginx/sites-enabled/voice.gpt60.com.conf
   nginx -t && systemctl reload nginx
   certbot certonly --webroot -w /var/lib/letsencrypt-remote-voice \
     --cert-name voice.gpt60.com -d voice.gpt60.com --non-interactive
   # 再装完整配置（80 + 443）
   install -m 644 "$D/nginx.conf" /etc/nginx/sites-available/voice.gpt60.com.conf
   install -d -m 755 /etc/letsencrypt/renewal-hooks/deploy
   install -m 755 "$D/reload-nginx.sh" /etc/letsencrypt/renewal-hooks/deploy/remote-voice-reload-nginx.sh
   nginx -t && systemctl reload nginx
   ```

## 日常升级

只替换二进制，更新源码同法覆盖 `server/`、`deploy/`（不动 `server/data/`）：

```sh
scp server/dist/server-linux-amd64 root@38.76.180.162:/root/server-linux.new
ssh root@38.76.180.162 'install -m 755 /root/server-linux.new /opt/remote-voice/server/server-linux \
  && rm /root/server-linux.new && systemctl restart remote-voice-server'
```

回滚二进制：保留上一版为 `/opt/remote-voice/server/server-linux.bak`，需要时 `install` 回去再 `restart`。

## 登记 Mac

`devices.json` 中的设备无需重新登记；新增 Mac 必须走 SSH 隧道到私有 TLS 入口（HTTPS 入口只放行已登记设备）：

```sh
ssh -N -L 19432:127.0.0.1:9432 root@38.76.180.162
```

在 Mac App 的连接设置填 `127.0.0.1:19432` 完成首次登记，随后把地址切回 `https://voice.gpt60.com`。所有 Mac 使用同一个服务器密码。

## 证书与续期

- 证书：`/etc/letsencrypt/live/voice.gpt60.com/fullchain.pem`（RSA，90 天，certbot 自动续期）。
- 该机 certbot 为 1.21，**不支持 `--run-deploy-hooks` 参数**；`renewal-hooks/deploy` 下的脚本在续期成功后自动执行，无需该参数。
- `reload-nginx.sh` 只在 `RENEWED_LINEAGE=/etc/letsencrypt/live/voice.gpt60.com` 时 `nginx -t && systemctl reload nginx`。
- 手动验证：`certbot renew --dry-run`（不要加 `--run-deploy-hooks`）。

## 验证

```sh
curl -fsS https://voice.gpt60.com/healthz                 # remote-voice ok
curl -sSI http://voice.gpt60.com/healthz | grep -i location  # 301 → https
curl -sS -m 3 -o /dev/null -w '%{http_code}\n' \
  -H 'Connection: Upgrade' -H 'Upgrade: remote-voice' https://voice.gpt60.com/relay  # 101（随后超时属正常）
echo | openssl s_client -connect voice.gpt60.com:443 -servername voice.gpt60.com -verify_return_error 2>&1 \
  | grep 'Verify return code'                              # 0 (ok)
```

中继日志关键字：`https relay accepted` → `mac authed device=...` → `mac registered name=... password=false` → `authenticated role=phone` / `bridged`。

## 回滚（旧机 118.193.40.160）

旧机仍在运行且未被改动：源码 `/home/ubuntu/services/`，主单元 `/etc/systemd/system/remote-voice-server.service` + drop-in `remote-voice-server.service.d/https.conf`（`-addr 127.0.0.1:9432 -http-addr 127.0.0.1:19432`），Nginx 站点与证书保留。

回滚步骤：把 `voice.gpt60.com` 的 A 记录切回 `118.193.40.160`；新机停用站点并停服：

```sh
rm /etc/nginx/sites-enabled/voice.gpt60.com.conf && nginx -t && systemctl reload nginx
systemctl disable --now remote-voice-server
```

## 注意事项

- **禁止**用 rsync/scp 覆盖 `server/data/`：会替换 TLS 私钥、服务器密码哈希与设备登记。
- **禁止**在生产机 `git clone` 仓库：历史可能含敏感信息；按上面的 `git archive` + `scp` 流程只上传已提交工作树。
- 只对外开放 80/443；`9432` 与 `19432` 均绑定 `127.0.0.1`，不要在云安全组放行 9432。
- Nginx 的 `server_name voice.gpt60.com` 块**不要开 http2**：`Upgrade` 升级不走 h2。
