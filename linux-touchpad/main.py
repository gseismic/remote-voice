#!/usr/bin/env python3
"""Remote Input 的 Linux X11 接收窗口。仅用户主动开启后监听。"""

import argparse
import asyncio
import fcntl
import os
import queue
import threading
import tkinter as tk
from tkinter import messagebox, ttk

from PIL import ImageTk
import qrcode

from network import HOME, PORT, Identity, Receiver, lan_addresses
from pointer import Pointer, unlocked

BG, CARD, TEXT, SOFT = "#0e1116", "#1a212b", "#e6e9ee", "#aeb9c6"
GOLD, GREEN, RED = "#f5b83d", "#54cf80", "#ff857e"


class Window:
    def __init__(self, root, args):
        self.root = root
        self.identity = Identity()
        self.messages = queue.Queue()
        self.stop = None
        self.exiting = False
        self.popup = None
        self.running = False
        self.active = ""
        root.title("Remote Input · Linux 触摸板")
        root.configure(bg=BG, padx=24, pady=20)
        root.resizable(False, False)
        root.protocol("WM_DELETE_WINDOW", self.quit)
        self.label(root, "REMOTE INPUT     /     LINUX   X11", GOLD, 10, True).pack(anchor="w")
        row = tk.Frame(root, bg=BG)
        row.pack(fill="x", pady=(8, 18))
        self.label(row, "手机触摸板", TEXT, 20, True).pack(side="left")
        self.label(row, self.identity.name, SOFT, 11).pack(side="right")
        self.info = tk.Frame(root, bg=CARD, padx=18, pady=14)
        self.info.pack(fill="x")
        self.state = self.label(self.info, "未开启", TEXT, 14, True)
        self.state.pack(anchor="w")
        self.detail = self.label(self.info, "打开手机上的「触摸板」，扫码配对这台电脑。", SOFT, 10)
        self.detail.configure(wraplength=390, justify="left")
        self.detail.pack(anchor="w", pady=(6, 0))
        ips = lan_addresses()
        self.address = tk.StringVar(value=args.ip or (ips[0] if ips else ""))
        self.lan = tk.BooleanVar(value=bool(self.address.get()) and not args.relay_only)
        self.relay = tk.BooleanVar(value=args.relay or args.relay_only)
        self.lan_check, self.lan_status = self.route("局域网直连", self.lan)
        self.ip = ttk.Combobox(root, textvariable=self.address, values=ips, state="readonly", width=38)
        self.ip.pack(fill="x", padx=4, pady=(4, 0))
        self.relay_check, self.relay_status = self.route("允许服务器中转", self.relay)
        self.label(root, "voice-lz.github.ren   ·   端到端 TLS", SOFT, 10).pack(anchor="w", padx=6)
        self.toggle = self.button(root, "开启接收", self.switch, GOLD, BG)
        self.toggle.pack(fill="x", pady=(22, 10))
        row = tk.Frame(root, bg=BG)
        row.pack(fill="x")
        self.qr = self.button(row, "显示配对码", self.show_code, CARD, TEXT)
        self.qr.pack(side="left", fill="x", expand=True, padx=(0, 6))
        self.reset = self.button(row, "重置配对", self.reset_pair, CARD, TEXT)
        self.reset.pack(side="left", fill="x", expand=True, padx=(6, 0))
        self.label(root, "仅允许已配对手机控制指针。关闭窗口或锁屏后停止。", SOFT, 10).pack(pady=(16, 0))
        self.root.after(60, self.poll)
        if args.start:
            self.switch()

    def label(self, parent, text, color, size, bold=False):
        return tk.Label(parent, text=text, bg=parent["bg"], fg=color,
                        font=("Noto Sans CJK SC", size, "bold" if bold else "normal"))

    def button(self, parent, text, command, bg, fg):
        return tk.Button(parent, text=text, command=command, relief="flat", bd=0, pady=9,
                         bg=bg, fg=fg, activebackground=SOFT, activeforeground=BG,
                         font=("Noto Sans CJK SC", 11, "bold"), cursor="hand2")

    def route(self, label, value):
        row = tk.Frame(self.root, bg=BG)
        row.pack(fill="x", pady=(14, 0))
        check = tk.Checkbutton(row, text=label, variable=value, bg=BG, fg=TEXT,
                               activebackground=BG, activeforeground=TEXT, selectcolor=CARD,
                               disabledforeground=SOFT, font=("Noto Sans CJK SC", 11))
        check.pack(side="left")
        state = self.label(row, "未开启", SOFT, 10)
        state.pack(side="right")
        return check, state

    def show_code(self):
        if self.popup and self.popup.winfo_exists():
            self.popup.lift()
            return
        win = self.popup = tk.Toplevel(self.root)
        win.title("触摸板配对")
        win.configure(bg=BG, padx=20, pady=16)
        self.label(win, "在手机「触摸板」中点「扫码配对电脑」", TEXT, 12, True).pack()
        qr = qrcode.QRCode(box_size=6, border=4)
        qr.add_data(self.identity.pairing(self.address.get()))
        win.image = ImageTk.PhotoImage(qr.make_image().get_image())
        tk.Label(win, image=win.image, bg=BG).pack(pady=14)
        self.label(win, "此码能授权控制本机，请勿转发。", GOLD, 10).pack()
        self.button(win, "关闭", win.destroy, CARD, TEXT).pack(fill="x", pady=(12, 0))
        win.after(120000, win.destroy)

    def reset_pair(self):
        if messagebox.askyesno("重置配对", "所有旧触摸板配对码都会失效，手机需要重新扫码。"):
            if self.popup:
                self.popup.destroy()
            self.identity = Identity(reset=True)
            self.detail.configure(text="已重置配对，请重新扫码。")

    def switch(self):
        if self.running:
            self.stop.set()
            self.toggle.configure(state="disabled", text="正在停止…")
            return
        ip = self.address.get() if self.lan.get() else ""
        relay = self.relay.get()
        if not ip and not relay:
            return self.detail.configure(text="请先选择可用的局域网地址或允许服务器中转。")
        if os.getenv("XDG_SESSION_TYPE") == "wayland" or not unlocked():
            return self.detail.configure(text="需要当前用户已解锁的 X11 桌面会话。")
        self.running = True
        self.stop = threading.Event()
        self.lan_status.configure(text=f"监听中 · {PORT}" if ip else "未开启")
        self.relay_status.configure(text="连接中" if relay else "未开启")
        self.state.configure(text="等待手机连接", fg=GOLD)
        self.detail.configure(text="首次使用请显示配对码，已配对可直接在手机上连接。")
        self.toggle.configure(text="停止接收", bg=RED)
        for view in (self.lan_check, self.relay_check, self.ip, self.reset):
            view.configure(state="disabled")
        threading.Thread(target=self.worker, args=(ip, relay), daemon=False).start()

    def worker(self, ip, relay):
        def notify(key, value):
            self.messages.put((key, value))
        try:
            pointer = Pointer()
            try:
                asyncio.run(Receiver(self.identity, pointer, notify).run(ip, relay, self.stop, unlocked))
            finally:
                pointer.close()
        except Exception as error:
            notify("error", f"启动失败，请检查 X11、地址及端口（{type(error).__name__}）")
        finally:
            notify("stopped", "")

    def poll(self):
        while not self.messages.empty():
            key, value = self.messages.get()
            if key == "active":
                self.active = value
                if value:
                    self.detail.configure(text="手机正在控制本机指针。点「停止接收」结束控制。")
                elif not self.stop.is_set():
                    self.detail.configure(text="手机已断开，可从触摸板页面重新连接。")
                self.state.configure(text="正在控制  ·  " + value if value else "等待手机连接",
                                     fg=GREEN if value else GOLD)
                if value and self.popup:
                    self.popup.destroy()
            elif key in ("lan", "relay"):
                widget = self.lan_status if key == "lan" else self.relay_status
                widget.configure(text=value, fg=GREEN if value == "已就绪" else SOFT)
            elif key == "error":
                self.detail.configure(text=value)
            elif key == "stopped":
                if self.exiting:
                    return self.root.destroy()
                self.running = False
                if self.stop.is_set():
                    self.detail.configure(text="已断开手机。可修改连接方式后重新开启。")
                self.state.configure(text="已停止", fg=TEXT)
                self.toggle.configure(text="开启接收", state="normal", bg=GOLD)
                for view in (self.lan_check, self.relay_check, self.reset):
                    view.configure(state="normal")
                self.ip.configure(state="readonly")
                for label in (self.lan_status, self.relay_status):
                    label.configure(text="未开启", fg=SOFT)
        self.root.after(60, self.poll)

    def quit(self):
        if not self.running:
            return self.root.destroy()
        self.exiting = True
        self.switch()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--start", action="store_true", help="打开窗口并立即开启接收")
    parser.add_argument("--ip", help="指定本机局域网 IPv4 地址")
    parser.add_argument("--relay", action="store_true", help="同时允许经服务器连接")
    parser.add_argument("--relay-only", action="store_true", help="仅使用服务器连接")
    args = parser.parse_args()
    root = tk.Tk()
    HOME.mkdir(mode=0o700, parents=True, exist_ok=True)
    lock = (HOME / "window.lock").open("a")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        root.withdraw()
        messagebox.showinfo("Remote Input", "接收器已启动，请从任务栏恢复窗口。")
    else:
        app = Window(root, args)
        root.mainloop()
