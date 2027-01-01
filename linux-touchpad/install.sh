#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
interpreter="$(command -v python3)"
"$interpreter" -c 'import tkinter, PIL.ImageTk, qrcode, cryptography, Xlib'
dest="${XDG_DATA_HOME:-$HOME/.local/share}"
install -d "$dest/remote-input" "$dest/applications"
install -m 644 main.py pointer.py network.py "$dest/remote-input/"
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
