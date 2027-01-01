#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
dest="${XDG_DATA_HOME:-$HOME/.local/share}"
interpreter="$(command -v python3)"
# 按说明创建的专用环境优先，避免再次安装时意外绑定 PATH 中的点阵版 Tk。
if [[ -x "$dest/remote-input-venv/bin/python3" ]]; then
    interpreter="$dest/remote-input-venv/bin/python3"
fi
"$interpreter" - <<'PY'
import os
import tkinter as tk
from tkinter import font
from main import configure_fonts

if os.environ.get("DISPLAY"):
    root = tk.Tk()
    root.withdraw()
    configure_fonts(root)
    family = font.nametofont("TkTextFont", root=root).actual("family")
    root.destroy()
    if family.lower() == "fixed":
        raise SystemExit("当前 Tk 只能使用点阵字体。请按 README.md 用系统 Python 创建专用环境后重试。")
    print("触摸板字体", family)
PY
install -d "$dest/remote-input" "$dest/applications"
install -m 644 main.py pointer.py network.py projection.py "$dest/remote-input/"
cat > "$dest/applications/remote-input.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Remote Input 触摸板
Comment=让手机通过局域网或服务器控制本机鼠标
Exec="$interpreter" "$dest/remote-input/main.py"
Icon=input-touchpad
Terminal=false
Categories=Utility;
EOF
echo "已安装到 $dest/applications/remote-input.desktop"
