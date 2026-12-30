# Dusklink 1.0.5 从 Nginx 切换到 Caddy

本配置用于已有的 Linux Docker Compose 部署，沿用本地镜像 `localhost/4dm-server:1.0.5`、数据库 `./data/4dm.sqlite3` 和备份目录 `./backup`。切换前保留原来的 `nginx.conf`、`./certs` 和数据库备份。

## 切换

确认 `dusklink.lnatpunblhna.org` 直接解析到服务器，安全组和防火墙允许 TCP 80、443 和 47830。80 和 443 交给 Caddy，47830 用于桌面端和通话中继，8787 只在容器网络内访问。

将 `dusklink-caddy.tar.gz` 上传到原 `docker-compose.tls.yml` 所在的目录。在该目录以 root 执行以下命令。先保存旧配置，再解压新文件。最后两步会短暂停服。

```sh
cp -n docker-compose.tls.yml docker-compose.nginx.yml &&
tar -xzf dusklink-caddy.tar.gz &&
install -d -m 700 -o 10001 -g 10001 ./caddy-certs &&
docker compose -f docker-compose.tls.yml config -q &&
docker compose -f docker-compose.tls.yml pull caddy &&
docker compose -f docker-compose.nginx.yml down &&
docker compose -f docker-compose.tls.yml up -d
```

直接使用仓库文件时，将上面的解压命令换成复制 `docker-compose.tls.yml`、`Caddyfile` 和 `dusklink-tls.sh` 的步骤。保留原部署目录和 Compose 项目名。

## 检查

```sh
docker compose -f docker-compose.tls.yml logs --tail=80 caddy 4dm-server
curl -fsS -o /dev/null -w '%{http_code}\n' https://dusklink.lnatpunblhna.org/
openssl s_client -connect dusklink.lnatpunblhna.org:47830 \
  -servername dusklink.lnatpunblhna.org -verify_hostname dusklink.lnatpunblhna.org \
  -verify_return_error -brief </dev/null
```

网页应返回 200，原生端应通过 TLS 证书校验。桌面端填写 `tls://dusklink.lnatpunblhna.org:47830`。首次签发完成前服务端会等待，网页可能短暂返回 502。若迟迟没有启动，检查 Caddy 日志、DNS、端口和 `./caddy-certs` 的属主。

[Caddy 自动签发并续期证书](https://caddyserver.com/docs/automatic-https)。保留 `caddy_data` 卷和 `./caddy-certs` 目录，不要执行 `down -v`。两个容器使用 UID 10001，服务端只读挂载站点证书目录，无法读取 Caddy 的 ACME 账户私钥。1.0.5 只在启动时加载证书，脚本每分钟检查一次。证书变化后容器自动重启，通话需要重新加入。

## 回退

如果签发失败且需要恢复原服务，保留新证书目录和卷，使用备份的 Nginx 配置启动。

```sh
docker compose -f docker-compose.tls.yml down &&
cp -p docker-compose.nginx.yml docker-compose.tls.yml &&
docker compose -f docker-compose.tls.yml up -d
```
