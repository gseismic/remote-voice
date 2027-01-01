"""在已认证的指针连接内按需提供桌面帧和绝对坐标输入。"""

import asyncio
from io import BytesIO
import os
import struct

from PIL import Image, ImageGrab

FRAME, END, IDLE, UP, DOWN = 16, 17, 18, 32, 33
MAX_JPEG = 1024 * 1024


def capture(relayed):
    # 指定 X11，避免 Pillow 回退到外部截屏程序。图像只保留在内存中。
    image = ImageGrab.grab(xdisplay=os.environ["DISPLAY"])
    size = image.size
    image.thumbnail((960, 720) if relayed else (1440, 1080), Image.Resampling.BILINEAR)
    buf = BytesIO()
    image.save(buf, format="JPEG", quality=65 if relayed else 80)
    if not 0 < buf.tell() <= MAX_JPEG:
        raise ValueError("单帧过大")
    return size, buf.getvalue()


class Projection:
    def __init__(self, receiver, writer, route):
        self.receiver = receiver
        self.writer = writer
        self.relayed = route == "服务器中转"
        self.stream = 0
        self.size = None
        self.task = None
        self.next_frame = 0

    def end(self):
        if self.task and not self.task.done():
            self.task.cancel()
        self.task = None
        if self.stream:
            self.receiver.pointer.release()
            self.receiver.notify("projection", False)
        self.stream = 0
        self.size = None

    def accept(self, op, x, y, wheel, pan):
        if op == IDLE:
            return not (x or y or wheel or pan)
        if op == END and not (x or y or wheel or pan):
            self.end()
            return True
        if op == FRAME and x > 0 and not (y or wheel or pan):
            if not self.receiver.allow_screen:
                self.writer.write(struct.pack("!cH", b"D", x))
                return True
            if not self.stream:
                self.receiver.pointer.release()
                self.stream = x
                self.receiver.notify("projection", True)
            if self.stream != x or (self.task and not self.task.done()):
                return False
            self.task = asyncio.create_task(self.send_frame())
            return True
        if op in (UP, DOWN) and min(x, y) >= 0 and not pan:
            # 获取失败后在途的笔迹直接丢弃，不降级为相对鼠标。
            if self.stream and wheel == self.stream and self.size:
                self.receiver.pointer.absolute(op == DOWN, x, y, self.size)
            return True
        return False

    async def send_frame(self):
        loop = asyncio.get_running_loop()
        try:
            await asyncio.sleep(max(0, self.next_frame - loop.time()))
            self.next_frame = loop.time() + (0.125 if self.relayed else 0.06)
            if not self.receiver.can_share():
                return
            if self.size is None and not await asyncio.to_thread(self.receiver.unlocked):
                raise RuntimeError("桌面不可用")
            if not self.receiver.can_share():
                return
            size, jpeg = await asyncio.to_thread(capture, self.relayed)
            if not self.receiver.can_share() or not await asyncio.to_thread(self.receiver.unlocked):
                raise RuntimeError("桌面已停止共享")
            if self.size and self.size != size:
                raise RuntimeError("桌面尺寸已改变")
            if not self.receiver.can_share():
                return
            self.size = size
            # 同一个事件循环内一次写完整帧，避免与指针确认交错。
            self.writer.write(struct.pack("!cHI", b"J", self.stream, len(jpeg)) + jpeg)
        except (OSError, RuntimeError, ValueError, KeyError, ImportError):
            if self.receiver.can_share():
                self.writer.write(struct.pack("!cH", b"E", self.stream))
            self.task = None
            self.end()
