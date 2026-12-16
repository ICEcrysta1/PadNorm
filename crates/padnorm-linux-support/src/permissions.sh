# 仅由 pkexec 提权的内部任务执行，调用者身份取自 polkit。
# 只通过 fd 3 回应父进程，安装依赖产生的输出保留在终端。
exec 3>&1 >&2
fail() { echo "$*" >&3; exit 1; }
uid=$PKEXEC_UID
case "$uid" in ''|0|*[!0-9]*) fail "缺少有效的授权用户" ;; esac
[ "$(id -u)" = 0 ] && [ "$#" -ge 1 ] && [ "$#" -le 4 ] || fail "无效的配置请求"
hid=$1
shift
input= output= isolate=
for arg do
    case "$arg" in
        --input) input=1 ;;
        --virtual-output) output=1 ;;
        --hidraw) isolate=1 ;;
        *) fail "无效的授权选项" ;;
    esac
done

if [ "$input$isolate" ]; then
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
    # 跟随 vhci_hcd 就绪事件创建端口记录。目录归 root 所有，不截断已挂接端口的内容。
    files=
    for ((i=0; i<ports; i++)); do
        files+=" /run/vhci_hcd/port$i"
    done
    cat > /etc/udev/rules.d/71-padnorm-output.rules <<EOF
ACTION!="remove", SUBSYSTEM=="misc", KERNEL=="uinput", RUN+="/usr/bin/setfacl -m u:$uid:-w- /dev/uinput"
ACTION!="remove", SUBSYSTEM=="platform", KERNEL=="vhci_hcd.0", TEST=="attach", RUN+="/usr/bin/install -d -m 0711 /run/vhci_hcd", RUN+="/usr/bin/touch$files", RUN+="/usr/bin/chmod 0600$files", RUN+="/usr/bin/chown $uid$files", RUN+="/usr/bin/chown $uid /sys%p/attach", RUN+="/usr/bin/chmod 0200 /sys%p/attach"
EOF
fi

if [ "$input" ]; then
    cat > "/etc/udev/rules.d/71-padnorm-$model.rules" <<EOF
DEVPATH!="*/vhci_hcd.*/*", SUBSYSTEM=="input", KERNEL=="event*", KERNELS=="000[35]:$model.*", TAG+="uaccess"
DEVPATH!="*/vhci_hcd.*/*", SUBSYSTEM=="hidraw", KERNEL=="hidraw*", KERNELS=="000[35]:$model.*", TAG+="uaccess"
EOF
fi
if [ "$input$output" ]; then
    udevadm control --reload-rules
fi
if [ "$input" ]; then
    udevadm trigger --settle --action=change --parent-match="$parent" --subsystem-match=input --subsystem-match=hidraw
fi
if [ "$output" ]; then
    udevadm trigger --settle --action=change /sys/class/misc/uinput "$vhci"
fi
if [ -z "$isolate" ]; then
    echo OK >&3
    exit 0
fi
if ! command -v fuser >/dev/null; then
    [ -f /etc/arch-release ] || fail "请安装 psmisc"
    pacman -S --needed --noconfirm psmisc
fi
echo OK >&3
# 等 SDL 重新打开设备，核实父进程传回的句柄来自本次授权的实体。
read -r -t 15 -n 48 pid fd || exit 0
[[ $pid =~ ^[1-9][0-9]*$ && $fd =~ ^[0-9]+$ ]] || fail "无效的 hidraw 请求"
[[ $(stat -c %u "/proc/$pid") == "$uid" ]] || fail "手柄进程不属于授权用户"
proof=/proc/$pid/fd/$fd
node=$(readlink "$proof") || fail "手柄句柄已关闭"
[[ $node =~ ^/dev/hidraw[0-9]+$ && -c $node && ! -L $node ]] || fail "无效的 hidraw 设备"
sys=$parent/hidraw/${node##*/}
# 固定设备 inode，热拔插后绝不把旧权限写到同号的新节点上。
exec 4<"$node"
pin=/proc/$$/fd/4
flock -n 4 || fail "手柄正在被接管"
[[ $proof -ef $pin && -d $sys && $node -ef $pin ]] || fail "手柄已更换"
[[ $(stat -Lc %u "$pin") == 0 ]] || fail "hidraw 节点应由 root 持有"
mode=$(stat -Lc %a "$pin")
restore() {
    if [[ $node -ef $pin && -d $sys ]]; then
        chmod "$mode" "$pin"
        udevadm trigger --settle --action=add "$sys"
    fi
}
trap restore EXIT
trap 'exit 1' HUP INT TERM PIPE
# 撤掉访问掩码阻止新打开，通知现有客户端关闭句柄。SDL 保留自己的文件描述符。
chmod 0600 "$pin"
udevadm trigger --settle --action=remove "$sys"
for ((retry=0; retry<20; retry++)); do
    [[ $node -ef $pin && -d $sys ]] || fail "手柄已断开"
    busy=
    # 子进程不能继承锁定设备的 fd，否则会把自己的检查误判为外部占用。
    holders=$(exec fuser "$node" 4<&- 2>/dev/null) || fail "无法确认 $node 的占用进程"
    for owner in $holders; do
        if [[ $owner != "$pid" && $owner != "$$" ]]; then
            busy=$owner
            break
        fi
    done
    [[ $busy ]] || break
    sleep 0.05
done
[[ ! $busy ]] || fail "进程 $busy 仍在读取 $node，无法独占手柄"
echo OK >&3
# 正常释放和进程异常退出都会关闭管道。
read -r || :
