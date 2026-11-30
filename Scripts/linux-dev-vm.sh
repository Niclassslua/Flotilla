#!/usr/bin/env bash
# Provisions the OrbStack Ubuntu machine used for the Rust core's Linux work
# (docs/rust-core.md, M0 Spike B). Run from the Mac:
#
#   orb create ubuntu:noble flotilla-linux
#   orb -m flotilla-linux sudo bash Scripts/linux-dev-vm.sh
#
# Desktops (connect with macOS Screen Sharing, password `flotilla`):
#   vnc://flotilla-linux.orb.local:5901   X11, Xfce        (TigerVNC)
#   vnc://flotilla-linux.orb.local:5902   Wayland, Sway    (wayvnc)
#
# OrbStack machines have no GPU; GPUI renders through Mesa's software Vulkan
# (lavapipe), so frame rates there say nothing about real hardware.
set -euo pipefail

USER_NAME="${SUDO_USER:-$(logname)}"
HOME_DIR="$(getent passwd "$USER_NAME" | cut -d: -f6)"
VNC_PASSWORD="flotilla"

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends \
  xfce4 xfce4-terminal dbus-x11 tigervnc-standalone-server tigervnc-tools \
  sway wayvnc foot \
  mesa-vulkan-drivers vulkan-tools libvulkan1 \
  build-essential pkg-config cmake clang curl git tmux \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev \
  libxcb1-dev libxcb-xkb-dev libfontconfig-dev libfreetype-dev libssl-dev \
  libasound2-dev libzstd-dev libsqlite3-dev \
  fonts-dejavu fonts-noto-color-emoji ibus xclip wl-clipboard at-spi2-core

# Rust for the machine's user.
if [ ! -x "$HOME_DIR/.cargo/bin/cargo" ]; then
  sudo -u "$USER_NAME" sh -c 'curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal'
fi

# X11 desktop on :1 (port 5901).
sudo -u "$USER_NAME" mkdir -p "$HOME_DIR/.vnc" "$HOME_DIR/.config/sway" "$HOME_DIR/.config/wayvnc"
echo "$VNC_PASSWORD" | sudo -u "$USER_NAME" vncpasswd -f > "$HOME_DIR/.vnc/passwd"
chmod 600 "$HOME_DIR/.vnc/passwd"; chown "$USER_NAME:" "$HOME_DIR/.vnc/passwd"
cat > "$HOME_DIR/.vnc/xstartup" <<'EOF'
#!/bin/sh
unset SESSION_MANAGER DBUS_SESSION_BUS_ADDRESS
exec dbus-launch --exit-with-session startxfce4
EOF
chmod +x "$HOME_DIR/.vnc/xstartup"

# Wayland desktop: headless Sway exported by wayvnc on port 5902.
cat > "$HOME_DIR/.config/sway/config" <<'EOF'
output HEADLESS-1 resolution 1600x1000
exec wayvnc --config ~/.config/wayvnc/config 0.0.0.0 5902
bindsym Mod4+Return exec foot
EOF
cat > "$HOME_DIR/.config/wayvnc/config" <<EOF
enable_auth=true
username=$USER_NAME
password=$VNC_PASSWORD
EOF
chown -R "$USER_NAME:" "$HOME_DIR/.vnc" "$HOME_DIR/.config"

cat > /etc/systemd/system/flotilla-x11-vnc.service <<EOF
[Unit]
Description=Xfce desktop over VNC (:1)
After=network.target
[Service]
User=$USER_NAME
ExecStartPre=-/usr/bin/vncserver -kill :1
ExecStart=/usr/bin/vncserver :1 -fg -localhost no -geometry 1600x1000 -depth 24
Restart=on-failure
[Install]
WantedBy=multi-user.target
EOF

cat > /etc/systemd/system/flotilla-wayland-vnc.service <<EOF
[Unit]
Description=Headless Sway over wayvnc (5902)
After=network.target
[Service]
User=$USER_NAME
RuntimeDirectory=flotilla-wayland
RuntimeDirectoryMode=0700
Environment=WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman XDG_RUNTIME_DIR=/run/flotilla-wayland
ExecStart=/usr/bin/sway
Restart=on-failure
[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now flotilla-x11-vnc.service flotilla-wayland-vnc.service
echo "Ready: vnc://flotilla-linux.orb.local:5901 (X11) and :5902 (Wayland), password $VNC_PASSWORD"
