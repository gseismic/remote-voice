# voice.github.ren 公网中继

目标站点 `https://voice.github.ren`。上线状态见 [PLAN-050 结果](../../docs/dev/PLAN-050-relay-domain-OUTCOME.md)。SSH 目标用开发机私有说明中的地址，以下以环境变量 `RV_SSH` 表示。旧站独立保留，不能通过 HTTP 301 将旧的 Upgrade 长连接迁到新域名。

## 首次部署

1. 核对域名 A 记录直指新机，无冲突的 AAAA。核对共享 Nginx、证书目录和 systemd，确认 9432 和 19432 空闲。发布只包含已推送的 main 提交中的 `server/`、本目录和单独构建的 Linux 二进制，排除运行数据及 Git 历史。

   开发机执行以下命令，先在目标机创建私有临时目录。

   ```sh
   set -eu
   : "${RV_SSH:?请先指定 SSH 目标}"
   git fetch origin main
   test -z "$(git status --porcelain)"
   test "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)"
   (cd server && go vet . ./cmd/... ./internal/... && go test -race . ./cmd/... ./internal/...)
   scripts/build-server.sh linux-amd64
   tmp=$(mktemp -d)
   git archive --format=tar.gz -o "$tmp/source.tar.gz" HEAD server deploy/voice.github.ren
   cp server/dist/server-linux-amd64 "$tmp/"
   (cd "$tmp" && sha256sum source.tar.gz server-linux-amd64 > SHA256SUMS)
   stage=$(ssh "$RV_SSH" 'mktemp -d /root/remote-voice.XXXXXXXX')
   scp "$tmp/"* "$RV_SSH:$stage/"
   echo "$stage"
   ```

2. 在目标机以 root 安装。将 `stage` 设为上一步输出。只适用于首次安装，已有目录时停止并检查。升级时保留原目录、运行身份及 `server/data/`，不要递归更改属主。

   ```sh
   set -eu
   cd "${stage:?请指定上传目录}"
   sha256sum -c SHA256SUMS
   base=/opt/remote-voice
   mkdir -m 755 "$base"
   id -u remote-voice >/dev/null 2>&1 || useradd --system --user-group --no-create-home --home-dir "$base" --shell /usr/sbin/nologin remote-voice
   tar --no-same-owner -xzf source.tar.gz -C "$base"
   install -m 755 server-linux-amd64 "$base/server/server-linux"
   install -d -m 700 -o remote-voice -g remote-voice "$base/server/data"
   ```

3. 保留原登记时，在启动前把上一台生产机的 `/opt/remote-voice/server/data/devices.json` 经 SSH 传到目标机的私有临时文件，核对两端 SHA-256 和 JSON 内容结构，设为 `remote-voice:remote-voice 0600`。仅在目标文件不存在时安装。禁止将管道直接重定向到正式文件。若服务已启动，导入后须重启才能加载。空库启动时按下文先登记 Mac。

4. 安装服务，确认两个端口都只在回环监听。

   ```sh
   D=/opt/remote-voice/deploy/voice.github.ren
   install -m 644 "$D/remote-voice-server.service" /etc/systemd/system/
   systemctl daemon-reload
   systemctl enable --now remote-voice-server
   ss -lntp | grep -E ':(9432|19432) '
   curl -fsS http://127.0.0.1:19432/healthz
   ```

## Nginx 和证书

在新机分两阶段启用。已有站点不要重复执行第一阶段。这个站点使用 HTTP/1.1 Upgrade，保持共享 443 监听的 HTTP/1.1 支持。

```sh
set -eu
D=/opt/remote-voice/deploy/voice.github.ren
site=/etc/nginx/sites-available/voice.github.ren.conf
webroot=/var/lib/letsencrypt-remote-voice
test ! -e "$site"
install -d -m 755 "$webroot/.well-known/acme-challenge"
sed '/^# 证书签发后启用/,$d' "$D/nginx.conf" > "$site"
ln -s "$site" /etc/nginx/sites-enabled/
nginx -t && systemctl reload nginx
```

从公网确认 DNS 指向目标机、ACME 测试文件能取回后，再执行以下命令。该机已注册 Certbot 账户。

```sh
set -eu
D=/opt/remote-voice/deploy/voice.github.ren
certbot certonly --webroot -w /var/lib/letsencrypt-remote-voice \
  --cert-name voice.github.ren -d voice.github.ren --non-interactive
install -m 644 "$D/nginx.conf" /etc/nginx/sites-available/voice.github.ren.conf
install -Dm 755 "$D/reload-nginx.sh" /etc/letsencrypt/renewal-hooks/deploy/remote-voice-reload-nginx.sh
nginx -t && systemctl reload nginx
certbot renew --dry-run --cert-name voice.github.ren
```

## 登记 Mac

已有登记且沿用同一 Mac 的设备身份时，直接修改 Mac 连接设置为 `https://voice.github.ren` 并连接。空库或新增 Mac 时，先在 Mac 上建立 SSH 隧道。

```sh
ssh -o ExitOnForwardFailure=yes -N -L 127.0.0.1:19432:127.0.0.1:9432 "$RV_SSH"
```

Mac 暂填 `127.0.0.1:19432`，设置统一的服务器密码并连接，等到「等待手机」。随后切回 `https://voice.github.ren`，连接成功后关闭隧道。Android 扫描 Mac 新二维码，确认选中新的中继和 Mac。原有客户端保存的地址不会随升级变化。

## 验收和回退

- HTTP 访问 `/healthz` 应 301 到同域 HTTPS。用 `curl -fsS https://voice.github.ren/healthz` 检查证书和响应正文 `remote-voice ok`。
- `curl --http1.1 -i -m 3 -H 'Connection: Upgrade' -H 'Upgrade: remote-voice' https://voice.github.ren/relay` 应先返回 101，随后等待认证可能超时。
- `journalctl -u remote-voice-server` 确认 Mac 登记、手机登录、桥接与音频帧。真机检查 PTT、Fn 与 BlackHole 出声。
- 需要回退时先确认旧站可用，在 Mac 恢复原 HTTPS 地址，手机切回旧中继。确认无新站连接后可停用新站软链，`nginx -t` 成功才重载，再停新站单元。保留数据和证书。
