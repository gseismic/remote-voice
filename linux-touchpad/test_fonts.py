"""只在隔离显示器上检查接收窗口，不读取或生成真实身份。"""

import os
from types import SimpleNamespace
import tkinter as tk
from tkinter import font
import unittest
from unittest.mock import patch

from main import Window


@unittest.skipUnless(os.getenv("REMOTE_INPUT_XVFB") == "1", "仅隔离显示器可运行")
class FontTests(unittest.TestCase):
    def test_window_fonts(self):
        """检查正文、地址、选项和按钮的实际字体及配对弹窗布局。"""
        root = tk.Tk()
        self.addCleanup(root.destroy)
        args = SimpleNamespace(start=False, ip="192.168.1.20", relay=True, relay_only=False)
        with patch("main.Identity") as identity, patch("main.lan_addresses", return_value=[args.ip]):
            identity.return_value.name = "linux-pc"
            identity.return_value.pairing.return_value = "test-only"
            window = Window(root, args)
        window.show_code()
        root.update_idletasks()
        for control in (window.detail, window.ip, window.lan_check, window.relay_check,
                        window.toggle, window.qr, window.reset, *window.popup.winfo_children()):
            with self.subTest(control=control):
                actual = font.Font(root=root, font=control["font"]).actual()
                self.assertNotEqual(actual["family"].lower(), "fixed")
                if "Noto Sans CJK SC" in font.families(root):
                    self.assertEqual(actual["family"], "Noto Sans CJK SC")
                self.assertGreaterEqual(control.winfo_width(), control.winfo_reqwidth())
                self.assertGreaterEqual(control.winfo_height(), control.winfo_reqheight())
        self.assertFalse(window.running)
        self.assertFalse(window.share.get())
        window.share_check.invoke()
        with patch("main.unlocked", return_value=True), patch("main.threading.Thread"):
            window.switch()
        self.assertTrue(window.running)
        self.assertFalse(window.popup.winfo_exists())
        self.assertEqual(window.qr["state"], "disabled")
        self.assertEqual(window.share_check["state"], "disabled")
        window.messages.put(("projection", True))
        window.poll()
        self.assertEqual(window.share_status["text"], "正在共享")
        window.switch()
        window.messages.put(("stopped", ""))
        window.poll()
        self.assertFalse(window.share.get())
        self.assertEqual(window.qr["state"], "normal")
