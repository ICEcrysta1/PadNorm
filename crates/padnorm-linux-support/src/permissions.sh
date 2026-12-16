# 仅由 pkexec 提权的内部任务执行，调用者身份取自 polkit。
fail() { echo "$*" >&2; exit 1; }
uid=$PKEXEC_UID
case "$uid" in ''|0|*[!0-9]*) fail "缺少有效的授权用户" ;; esac
[ "$(id -u)" = 0 ] && [ "$#" -ge 1 ] && [ "$#" -le 2 ] || fail "无效的配置请求"
hid=$1
output=${2-}
[ -z "$output" ] || [ "$output" = --virtual-output ] || fail "无效的输出选项"

if [ "$hid" != - ]; then
    # 只接受内核枚举的 USB 或蓝牙手柄，不能把传入路径或名称写进规则。
    case "$hid" in *[!0-9A-F:.]*) fail "无效的 HID 标识" ;; esac
    printf '%s' "$hid" | grep -Eq '^000[35]:[0-9A-F]{4}:[0-9A-F]{4}\.[0-9A-F]+$' || fail "无效的 HID 标识"
    parent=$(readlink -e "/sys/bus/hid/devices/$hid")
    case "$parent" in */vhci_hcd.*/*) fail "不能授权虚拟手柄" ;; esac
    joystick=
    for event in "$parent"/input/input*/event*; do
        if udevadm info -q property "$event" | grep -qx 'ID_INPUT_JOYSTICK=1'; then
            joystick=1
            break
        fi
    done
    [ "$joystick" ] || fail "未找到对应的实体手柄"
    model=${hid#*:}
    model=${model%.*}
fi

if [ "$output" ]; then
    if ! command -v usbip >/dev/null || ! command -v setfacl >/dev/null; then
        [ -f /etc/arch-release ] || fail "请安装 usbip 客户端和 acl"
        pacman -S --needed --noconfirm usbip acl
    fi
    modprobe -a vhci_hcd uinput
    vhci=/sys/devices/platform/vhci_hcd.0
    ports=$(cat "$vhci/nports")
    printf '%s\n' vhci_hcd uinput > /etc/modules-load.d/padnorm.conf
    # 保持目录归 root 所有，只为调用者准备内核已有端口的记录文件。
    {
        echo "d /run/vhci_hcd 0711 root root -"
        i=0
        while [ "$i" -lt "$ports" ]; do
            echo "f /run/vhci_hcd/port$i 0600 $uid root -"
            i=$((i + 1))
        done
    } > /etc/tmpfiles.d/padnorm.conf
    systemd-tmpfiles --create /etc/tmpfiles.d/padnorm.conf
    cat > /etc/udev/rules.d/71-padnorm-output.rules <<EOF
ACTION!="remove", SUBSYSTEM=="misc", KERNEL=="uinput", RUN+="/usr/bin/setfacl -m u:$uid:-w- /dev/uinput"
ACTION!="remove", SUBSYSTEM=="platform", KERNEL=="vhci_hcd.0", TEST=="attach", RUN+="/usr/bin/chown $uid /sys%p/attach", RUN+="/usr/bin/chmod 0200 /sys%p/attach"
EOF
fi

if [ "$hid" != - ]; then
    cat > "/etc/udev/rules.d/71-padnorm-$model.rules" <<EOF
DEVPATH!="*/vhci_hcd.*/*", SUBSYSTEM=="input", KERNEL=="event*", KERNELS=="000[35]:$model.*", TAG+="uaccess"
DEVPATH!="*/vhci_hcd.*/*", SUBSYSTEM=="hidraw", KERNEL=="hidraw*", KERNELS=="000[35]:$model.*", TAG+="uaccess"
EOF
fi
udevadm control --reload-rules
if [ "$hid" != - ]; then
    udevadm trigger --settle --action=change --parent-match="$parent" --subsystem-match=input --subsystem-match=hidraw
fi
if [ "$output" ]; then
    udevadm trigger --settle --action=change /sys/class/misc/uinput "$vhci"
fi
