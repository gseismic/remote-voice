"""使用登录用户的 XTEST 扩展，限定相对移动、左右键和两个滚轮。"""

import os
import subprocess

from Xlib import X, display
from Xlib.ext import xtest


def unlocked():
    try:
        sid = os.getenv("XDG_SESSION_ID")
        if not sid:
            sid = subprocess.check_output(["loginctl", "show-user", str(os.getuid()), "-p", "Display",
                                           "--value"], text=True, timeout=1).strip()
        status = subprocess.check_output(["loginctl", "show-session", sid, "-p", "LockedHint",
                                          "-p", "Active", "-p", "Type"], text=True, timeout=1)
        return {"LockedHint=no", "Active=yes", "Type=x11"} <= set(status.splitlines())
    except (OSError, subprocess.SubprocessError):
        return False


class Pointer:
    def __init__(self):
        self.display = display.Display()
        if not self.display.has_extension("XTEST"):
            self.display.close()
            raise RuntimeError("当前显示器不支持 XTEST")
        self.buttons = 0

    def apply(self, buttons, x, y, wheel, pan):
        for mask, key in ((1, 1), (2, 3)):
            if (self.buttons ^ buttons) & mask:
                xtest.fake_input(self.display, X.ButtonPress if buttons & mask else X.ButtonRelease, key)
        self.buttons = buttons
        if x or y:
            xtest.fake_input(self.display, X.MotionNotify, 1, x=x, y=y)
        for steps, key in ((wheel, 4 if wheel > 0 else 5), (pan, 7 if pan > 0 else 6)):
            for _ in range(abs(steps)):
                xtest.fake_input(self.display, X.ButtonPress, key)
                xtest.fake_input(self.display, X.ButtonRelease, key)
        self.display.flush()

    def release(self):
        if self.buttons:
            self.apply(0, 0, 0, 0, 0)

    def absolute(self, down, x, y, size):
        root = self.display.screen().root
        geometry = root.get_geometry()
        if (geometry.width, geometry.height) != size:
            self.release()
            return
        px = round(x * (geometry.width - 1) / 32767)
        py = round(y * (geometry.height - 1) / 32767)
        # 先定位笔尖，再按下或释放，避免从上一个光标位置划出连线。
        xtest.fake_input(self.display, X.MotionNotify, 0, root=root.id, x=px, y=py)
        self.apply(int(down), 0, 0, 0, 0)

    def close(self):
        self.release()
        self.display.close()
