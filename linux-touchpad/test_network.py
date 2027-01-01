"""在临时目录和回环地址验证接收器；XTEST 测试仅由显式启用的 Xvfb 会话执行。"""

import asyncio
import json
from io import BytesIO
import os
from pathlib import Path
import ssl
import tempfile
import threading
import unittest
from unittest.mock import patch

from network import Identity, PACKET, Receiver
from projection import DOWN, END, FRAME, IDLE, capture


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

    def absolute(self, down, x, y, size):
        self.buttons = int(down)
        self.trace.append((down, x, y, size))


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

    async def test_screen_requires_opt_in(self):
        """普通鼠标授权无法取图或发送绝对笔迹，拒绝后仍能用触摸板。"""
        reader, writer, _ = await self.connect()
        with patch("projection.capture") as grab:
            writer.write(PACKET.pack(FRAME, 3, 0, 0, 0) + PACKET.pack(DOWN, 100, 200, 3, 0))
            self.assertEqual(await reader.readexactly(5), b"D\0\3..")
            grab.assert_not_called()
        writer.write(PACKET.pack(0, 9, 8, 0, 0))
        self.assertEqual(await reader.readexactly(1), b".")
        self.assertEqual(self.pointer.trace, [(0, 9, 8, 0, 0)])

    async def test_pen_and_end(self):
        """校验帧编号、心跳保持、旧笔迹丢弃和退出时松键。"""
        self.rx.allow_screen = True
        self.rx.unlocked = lambda: True
        reader, writer, _ = await self.connect()
        with patch("projection.capture", return_value=((800, 600), b"data")):
            writer.write(PACKET.pack(FRAME, 7, 0, 0, 0))
            self.assertEqual(await reader.readexactly(12), b".J\0\7\0\0\0\4data")
        writer.write(PACKET.pack(DOWN, 124, 56, 6, 0) + PACKET.pack(DOWN, 42, 54, 7, 0)
                     + PACKET.pack(IDLE, 0, 0, 0, 0))
        self.assertEqual(await reader.readexactly(3), b"...")
        self.assertEqual(self.pointer.trace, [(True, 42, 54, (800, 600))])
        self.assertEqual(self.pointer.buttons, 1)
        writer.write(PACKET.pack(END, 0, 0, 0, 0))
        self.assertEqual(await reader.readexactly(1), b".")
        self.assertEqual(self.pointer.buttons, 0)

    async def test_locked_no_frame(self):
        """桌面状态无法确认时不能下发图片。"""
        self.rx.allow_screen = True
        reader, writer, _ = await self.connect()
        with patch("projection.capture", return_value=((800, 600), b"private")):
            writer.write(PACKET.pack(FRAME, 1, 0, 0, 0))
            self.assertEqual(await reader.readexactly(4), b".E\0\1")

    async def test_identity(self):
        """普通重启保留控制授权，主动重置同时轮换目标、证书和配对令牌。"""
        old = Identity(Path(self.dir.name))
        self.assertEqual(old.pairing("10.2.3.4"), self.id.pairing("10.2.3.4"))
        new = Identity(Path(self.dir.name), reset=True)
        for key in ("token", "device", "pin"):
            self.assertNotEqual(getattr(old, key), getattr(new, key))


@unittest.skipUnless(os.getenv("REMOTE_INPUT_XVFB") == "1", "仅隔离显示器可运行")
class X11Tests(unittest.TestCase):
    def test_screen_pointer(self):
        """隔离桌面真实抓帧及绝对定位，验证按下和抬起时的像素位置。"""
        from PIL import Image
        from pointer import Pointer
        p = Pointer()
        self.addCleanup(p.close)
        root = p.display.screen().root
        size, data = capture(True)
        with Image.open(BytesIO(data)) as image:
            image.load()
            self.assertEqual(image.format, "JPEG")
            self.assertLessEqual(image.width, 960)
            self.assertLessEqual(image.height, 720)
        p.absolute(True, 0, 0, size)
        start = root.query_pointer()
        self.assertEqual((start.root_x, start.root_y, start.mask), (0, 0, 256))
        p.absolute(False, 32767, 32767, size)
        end = root.query_pointer()
        self.assertEqual((end.root_x, end.root_y, end.mask), (size[0]-1, size[1]-1, 0))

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
