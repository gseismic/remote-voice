"""在临时目录和回环地址验证接收器；XTEST 测试仅由显式启用的 Xvfb 会话执行。"""

import asyncio
import json
import os
from pathlib import Path
import ssl
import tempfile
import threading
import unittest

from network import Identity, PACKET, Receiver


class FakePointer:
    def __init__(self):
        self.buttons = 0
        self.trace = []

    def apply(self, *event):
        self.buttons = event[0]
        self.trace.append(event)

    def release(self):
        if self.buttons:
            self.apply(0, 0, 0, 0, 0)


class ReceiverTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.id = Identity(Path(self.dir.name))
        self.pointer = FakePointer()
        self.rx = Receiver(self.id, self.pointer, lambda *_: None)
        self.server = await asyncio.start_server(
            lambda r, w: self.rx.handle(r, w, "局域网"), "127.0.0.1", 0, ssl=self.id.context)
        self.addCleanup(self.server.close)
        self.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        pem = json.loads((Path(self.dir.name) / "identity.json").read_text())["pem"]
        self.tls.load_verify_locations(cadata=pem)

    async def connect(self, secret=None):
        reader, writer = await asyncio.open_connection(
            "127.0.0.1", self.server.sockets[0].getsockname()[1], ssl=self.tls,
            server_hostname="Remote Input")
        self.addCleanup(writer.close)
        writer.write(b"RIP1" + (secret or self.id.token).encode())
        reply = await asyncio.wait_for(reader.readexactly(2), 1)
        return reader, writer, reply

    async def test_only_one_authorized_session(self):
        """拒绝无效令牌和第二个会话，授权前不移动鼠标。"""
        self.assertEqual((await self.connect("0" * 64))[2], b"NO")
        self.assertEqual((await self.connect())[2], b"OK")
        self.assertEqual((await self.connect())[2], b"BY")
        self.assertEqual(self.pointer.trace, [])

    async def test_events_and_disconnect(self):
        """确认按键、负方向和滚轮与手机的九字节布局一致，并在 EOF 时释放。"""
        reader, writer, _ = await self.connect()
        writer.write(bytes.fromhex("01 ff fe 00 03 ff fc 00 05"))
        self.assertEqual(await reader.readexactly(1), b".")
        writer.close()
        await writer.wait_closed()
        for _ in range(20):
            if self.rx.active is None:
                break
            await asyncio.sleep(0.01)
        self.assertEqual(self.pointer.trace, [(1, -2, 3, -4, 5), (0, 0, 0, 0, 0)])

    async def test_timeout(self):
        """手机失联时不依赖 TCP 断开，接收器必须主动松键。"""
        reader, writer, _ = await self.connect()
        writer.write(PACKET.pack(2, 0, 0, 0, 0))
        self.assertEqual(await reader.readexactly(1), b".")
        self.assertEqual(await asyncio.wait_for(reader.read(), 4), b"")
        self.assertEqual(self.pointer.buttons, 0)

    async def check_stop(self, locked):
        reader, writer, _ = await self.connect()
        writer.write(PACKET.pack(1, 0, 0, 0, 0))
        self.assertEqual(await reader.readexactly(1), b".")
        self.assertEqual(self.pointer.buttons, 1)
        stop = threading.Event()
        if not locked:
            stop.set()
        await asyncio.wait_for(self.rx.run("", False, stop, lambda: not locked), 1)
        self.assertEqual(await asyncio.wait_for(reader.readexactly(1), 1), b"!")
        self.assertEqual(self.pointer.buttons, 0)
        self.assertTrue(self.rx.stopping)

    async def test_user_stop(self):
        """用户停止时先松键，手机获得明确的停止通知。"""
        await self.check_stop(locked=False)

    async def test_locked_session(self):
        """模拟桌面锁定，不依赖真实用户锁屏。"""
        await self.check_stop(locked=True)

    async def test_invalid(self):
        """拒绝未定义的按钮与超范围事件，不能触发实际控制。"""
        for data in [(4, 0, 0, 0, 0), (0, 10000, 0, 0, 0), (0, 0, 0, 129, 0)]:
            reader, writer, _ = await self.connect()
            writer.write(PACKET.pack(*data))
            self.assertEqual(await reader.read(), b"")
        self.assertEqual(self.pointer.trace, [])

    async def test_identity(self):
        """普通重启保留控制授权，主动重置同时轮换目标、证书和配对令牌。"""
        old = Identity(Path(self.dir.name))
        self.assertEqual(old.pairing("10.2.3.4"), self.id.pairing("10.2.3.4"))
        new = Identity(Path(self.dir.name), reset=True)
        for key in ("token", "device", "pin"):
            self.assertNotEqual(getattr(old, key), getattr(new, key))


@unittest.skipUnless(os.getenv("REMOTE_INPUT_XVFB") == "1", "仅隔离显示器可运行")
class X11Tests(unittest.TestCase):
    def test_xtest(self):
        """在隔离窗口直接观察 XTEST 位移、双轴滚轮和退出时释放的按钮。"""
        from Xlib import X
        from pointer import Pointer
        p = Pointer()
        self.addCleanup(p.close)
        root = p.display.screen().root
        window = root.create_window(0, 0, 400, 400, 0, p.display.screen().root_depth,
                                    X.InputOutput, X.CopyFromParent,
                                    event_mask=X.ButtonPressMask | X.ButtonReleaseMask)
        window.map()
        window.warp_pointer(100, 100)
        p.display.sync()
        p.apply(1, 15, -6, 1, -1)
        p.apply(2, 0, 0, -1, 1)
        p.release()
        xy = root.query_pointer()
        self.assertEqual((xy.root_x, xy.root_y, xy.mask), (115, 94, 0))
        events = []
        while p.display.pending_events():
            e = p.display.next_event()
            if e.type in (X.ButtonPress, X.ButtonRelease):
                events.append(e.detail if e.type == X.ButtonPress else -e.detail)
        self.assertEqual(events, [1, 4, -4, 6, -6, -1, 3, 5, -5, 7, -7, -3])
