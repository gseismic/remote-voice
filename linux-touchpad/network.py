"""指针专用配对、TLS 接收和 v4 中继。网络状态只由一个 asyncio 事件循环修改。"""

import asyncio
import contextlib
import datetime
import hashlib
import hmac
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import socket
import ssl
import struct
import subprocess
import tempfile

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID

from projection import Projection

PORT = 39761
RELAY = "voice-lz.github.ren"
PACKET = struct.Struct("!Bhhhh")
HOME = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "remote-input"


def lan_addresses():
    data = subprocess.check_output(["ip", "-j", "-4", "addr", "show", "up"], timeout=3)
    private = [ipaddress.ip_network(s) for s in ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")]
    return [a["local"] for dev in json.loads(data) if dev.get("operstate") != "DOWN"
            for a in dev["addr_info"]
            if a["scope"] == "global" and any(ipaddress.ip_address(a["local"]) in net for net in private)]


def digest(value):
    return hashlib.sha256(value.encode("ascii")).hexdigest()


class Identity:
    """所有可复用凭据存放在仅限本用户的配置目录，主机私钥不会进入二维码。"""

    def __init__(self, home=HOME, reset=False):
        home.mkdir(mode=0o700, parents=True, exist_ok=True)
        home.chmod(0o700)
        path = home / "identity.json"
        if reset or not path.exists():
            key = ec.generate_private_key(ec.SECP256R1())
            subject = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Remote Input")])
            now = datetime.datetime.now(datetime.timezone.utc)
            cert = (x509.CertificateBuilder().subject_name(subject).issuer_name(subject)
                    .serial_number(x509.random_serial_number()).public_key(key.public_key())
                    .not_valid_before(now - datetime.timedelta(days=1))
                    .not_valid_after(now + datetime.timedelta(days=3650)).sign(key, hashes.SHA256()))
            pem = (cert.public_bytes(serialization.Encoding.PEM)
                   + key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8,
                                       serialization.NoEncryption())).decode("ascii")
            with tempfile.NamedTemporaryFile("w", dir=home, delete=False) as tmp:
                json.dump(dict(key=secrets.token_hex(32), token=secrets.token_hex(32), pem=pem), tmp)
            os.replace(tmp.name, path)
        data = json.loads(path.read_text())
        self.key, self.token = data["key"], data["token"]
        self.device = digest(self.key)
        self.name = re.sub("[^A-Za-z0-9._-]", "-", socket.gethostname())[:40] or "Linux"
        cert = x509.load_pem_x509_certificate(data["pem"].encode("ascii"))
        self.pin = cert.fingerprint(hashes.SHA256()).hex()
        self.context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.context.minimum_version = ssl.TLSVersion.TLSv1_2
        with tempfile.NamedTemporaryFile("w", dir=home) as tmp:
            tmp.write(data["pem"])
            tmp.flush()
            self.context.load_cert_chain(tmp.name)

    def pairing(self, ip):
        return "|".join(("rip1", self.name, ip or "-", self.device, self.pin, self.token))


async def read_frame(reader):
    kind, size = struct.unpack("!BI", await reader.readexactly(5))
    if size > 65536:
        raise ValueError("中继帧过长")
    return kind, await reader.readexactly(size)


async def frame(writer, kind, body=b""):
    if isinstance(body, dict):
        body = json.dumps(body).encode("utf8")
    writer.write(struct.pack("!BI", kind, len(body)) + body)
    await asyncio.wait_for(writer.drain(), 5)


async def open_bridge(identity):
    reader, writer = await asyncio.open_connection(RELAY, 443, ssl=ssl.create_default_context(),
                                                    server_hostname=RELAY, limit=16384)
    try:
        writer.write((f"GET /relay HTTP/1.1\r\nHost: {RELAY}\r\nConnection: Upgrade\r\n"
                      "Upgrade: remote-voice\r\n\r\n").encode("ascii"))
        header = (await reader.readuntil(b"\r\n\r\n")).lower().split(b"\r\n")
        if not header[0].startswith(b"http/1.1 101 ") or b"upgrade: remote-voice" not in header:
            raise ConnectionError("中继升级失败")
        await frame(writer, 1, dict(proto=4, role="paired-mac", device_id="pair-" + identity.device,
                                    device_key=identity.key, secret=digest(identity.token)))
        kind, _ = await read_frame(reader)
        if kind != 2:
            raise ConnectionError("中继登记失败")
        await frame(writer, 8, {"name": "Remote Input"})
        return reader, writer
    except BaseException:
        writer.close()
        raise


async def relay_pump(reader, writer, local_port):
    # 中继仅处理 v4 外层帧。PEER_STATE 每次上线都建立新的本机流和 TLS 上下文。
    local = None
    upload = None

    async def to_relay(source):
        try:
            while data := await source.read(16384):
                await frame(writer, 4, data)
        except (OSError, asyncio.TimeoutError):
            pass
        # 本端主动结束时解除桥接，避免旧主机仍占用目标。
        writer.close()

    async def heartbeats():
        try:
            while True:
                await asyncio.sleep(8)
                await frame(writer, 5)
        except (OSError, asyncio.TimeoutError):
            writer.close()

    heartbeat = asyncio.create_task(heartbeats())
    try:
        while True:
            kind, payload = await asyncio.wait_for(read_frame(reader), 25)
            if kind == 5:
                await frame(writer, 6)
            elif kind == 7:
                if upload:
                    upload.cancel()
                    await asyncio.gather(upload, return_exceptions=True)
                    local.close()
                    upload = local = None
                if payload == b"\x01":
                    source, local = await asyncio.open_connection("127.0.0.1", local_port)
                    upload = asyncio.create_task(to_relay(source))
            elif kind == 4 and local:
                local.write(payload)
                await asyncio.wait_for(local.drain(), 4)
    finally:
        heartbeat.cancel()
        if upload:
            upload.cancel()
            local.close()
        writer.close()
        await asyncio.gather(heartbeat, *([upload] if upload else []), return_exceptions=True)


class Receiver:
    def __init__(self, identity, pointer, notify, allow_screen=False):
        self.identity, self.pointer, self.notify = identity, pointer, notify
        self.active = None
        self.clients = set()
        self.stopping = False
        self.stop = None
        self.allow_screen = allow_screen
        self.unlocked = lambda: False

    def can_share(self):
        return self.allow_screen and not self.stopping and not (self.stop and self.stop.is_set())

    async def handle(self, reader, writer, route):
        if self.stopping or len(self.clients) >= 12:
            writer.close()
            return
        self.clients.add(writer)
        screen = Projection(self, writer, route)
        try:
            hello = await asyncio.wait_for(reader.readexactly(68), 4)
            if not hmac.compare_digest(hello, b"RIP1" + self.identity.token.encode("ascii")):
                writer.write(b"NO")
            elif self.active or self.stopping:
                writer.write(b"BY")
            else:
                self.active = writer
                self.notify("active", route)
                writer.write(b"OK")
                while not self.stopping:
                    data = await asyncio.wait_for(reader.readexactly(PACKET.size), 2.5)
                    if self.stopping or (self.stop and self.stop.is_set()):
                        # 停止时由 run 统一发送结束标记，不再向桌面写入。
                        if not self.stopping:
                            writer.write(b"!")
                            await asyncio.wait_for(writer.drain(), 0.3)
                        break
                    state, x, y, wheel, pan = PACKET.unpack(data)
                    if state > 3:
                        if not screen.accept(state, x, y, wheel, pan):
                            break
                    elif screen.stream or max(abs(x), abs(y)) > 8192 or max(abs(wheel), abs(pan)) > 128:
                        break
                    elif state or x or y or wheel or pan or self.pointer.buttons:
                        self.pointer.apply(state, x, y, wheel, pan)
                    writer.write(b".")
                    await asyncio.wait_for(writer.drain(), 2)
        except (OSError, asyncio.IncompleteReadError, asyncio.TimeoutError):
            pass
        finally:
            self.clients.discard(writer)
            screen.end()
            if self.active is writer:
                self.pointer.release()
                self.active = None
                self.notify("active", "")
            writer.close()

    async def relay(self):
        listener = await asyncio.start_server(
            lambda r, w: self.handle(r, w, "服务器中转"), "127.0.0.1", 0,
            ssl=self.identity.context, ssl_handshake_timeout=5)
        async with listener:
            while not self.stopping:
                try:
                    self.notify("relay", "连接中")
                    reader, writer = await asyncio.wait_for(open_bridge(self.identity), 10)
                    self.notify("relay", "已就绪")
                    await relay_pump(reader, writer, listener.sockets[0].getsockname()[1])
                except (OSError, ValueError, asyncio.IncompleteReadError, asyncio.TimeoutError,
                        asyncio.LimitOverrunError):
                    pass
                self.notify("relay", "正在重连")
                await asyncio.sleep(2)

    async def run(self, ip, relay, stop, unlocked):
        listener = bridge = None
        self.stop = stop
        self.unlocked = unlocked
        try:
            if ip:
                try:
                    listener = await asyncio.start_server(
                        lambda r, w: self.handle(r, w, "局域网"), ip, PORT,
                        ssl=self.identity.context, ssl_handshake_timeout=5)
                    self.notify("lan", "已就绪")
                except OSError:
                    self.notify("lan", "无法监听，请检查地址和端口")
                    self.notify("error", "局域网监听失败，请检查地址和端口")
                    if not relay:
                        return
            if relay:
                bridge = asyncio.create_task(self.relay())
            while not stop.is_set():
                if not await asyncio.to_thread(unlocked):
                    self.notify("error", "会话已锁定或不可用，请解锁后重新开启")
                    break
                if bridge and bridge.done():
                    self.notify("error", "中继通道已停止，请检查网络并重新开启")
                    break
                # 唤醒时间和登录会话检查分开，用户点击停止后尽快松键。
                await asyncio.to_thread(stop.wait, 0.35)
        finally:
            self.stopping = True
            if listener:
                listener.close()
            self.pointer.release()
            if self.active:
                # 先让对端收到经 TLS 验证的停止标记，再撤销服务器桥接。
                with contextlib.suppress(OSError, asyncio.TimeoutError):
                    self.active.write(b"!")
                    await asyncio.wait_for(self.active.drain(), 0.3)
                    await asyncio.sleep(0.15)
            for writer in self.clients:
                writer.close()
            if bridge:
                bridge.cancel()
                await asyncio.gather(bridge, return_exceptions=True)
