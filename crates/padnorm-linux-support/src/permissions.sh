# 仅由 pkexec 提权的内部任务执行，fd 3 是给父进程的应答管道。
exec 3>&1 >&2
fail() { echo "$*" >&3; exit 1; }
uid=$PKEXEC_UID
[[ $(id -u) == 0 && $uid =~ ^[1-9][0-9]*$ && $# -gt 0 ]] || fail "无效的授权请求"
state=/run/padnorm-lease-$uid
rule=/run/udev/rules.d/71-padnorm-lease-$uid.rules
umask 077
shopt -s nullglob

# 只回滚仍指向原设备的授权。保留其他程序后来新增的 ACL 项。
restore_acl() {
    local record=$1 name node pin before current old applied
    name=${record##*/}
    name=${name%%.*}
    case $name in
        event*) node=/dev/input/$name ;;
        hidraw*) node=/dev/$name ;;
        *) return 1 ;;
    esac
    [[ -c $node ]] || return 0
    exec 6<"$node" || return 1
    pin=/proc/$$/fd/6
    [[ $record == "$state/$name.$(stat -Lc %d-%i "$pin").acl" ]] || return 0
    before=$(cat "$record") || return 1
    current=$(getfacl -cpnE "$pin") || return 1
    [[ $current != "$before" ]] || return 0
    if [[ -s $record.applied ]] && cmp -s "$record.applied" <(getfacl -cpnE "$pin"); then
        setfacl --set-file="$record" "$pin" || return 1
    else
        # 若接管期间有人修改过 ACL，只撤本次添加且未被再次修改的用户项。
        if [[ -s $record.applied ]]; then
            applied=$(grep "^user:$uid:" "$record.applied") || return 1
            grep -Fxq "$applied" <<<"$current" || return 0
        fi
        old=$(grep "^user:$uid:" <<<"$before" || :)
        if [[ $old ]]; then
            setfacl -n -m "$old" "$pin" || return 1
        elif grep -q "^user:$uid:" <<<"$current"; then
            setfacl -n -x "u:$uid" "$pin" || return 1
        fi
        if [[ ! -s $record.applied ]] && diff -q <(grep -Ev "^(user:$uid:|mask:)" <<<"$before") <(grep -Ev "^(user:$uid:|mask:)" <<<"$current") >/dev/null; then
            setfacl --set-file="$record" "$pin" || return 1
        fi
    fi
    exec 6<&-
}

# 先撤规则再通知桌面恢复设备。中途失败保留记录，下次在同一把锁下重试。
restore() {
    local failed=0 file sys node identity mode
    if [[ -e $state/rule ]]; then
        if [[ $(readlink "$rule" || :) == "$state/rule" ]]; then
            unlink "$rule" || failed=1
        fi
        udevadm control --reload-rules || failed=1
    fi
    if [[ -f $state/raw ]]; then
        read -r sys identity mode < "$state/raw" || return 1
        node=/dev/${sys##*/}
        if [[ -d $sys && -c $node && $(stat -c %d-%i "$node") == "$identity" ]]; then
            if [[ $(stat -c %a "$node") == 600 ]]; then
                chmod "$mode" "$node" || failed=1
            fi
            udevadm trigger --settle --action=add "$sys" || failed=1
        fi
    fi
    for file in "$state"/*.acl; do
        restore_acl "$file" || failed=1
    done
    if [[ -f $state/ports ]]; then
        for file in /run/vhci_hcd/port[0-9]*; do
            [[ -f $file && ! -L $file && -O $file ]] || continue
            if grep -Fxq -- "$(cat "$file")" "$state/ports"; then
                unlink "$file" || failed=1
            fi
        done
    fi
    ((failed == 0)) || return 1
    rm -f -- "$state"/{rule,raw,ports,pending} "$state"/*.acl "$state"/*.acl.applied || return 1
}

# 目录仅由 root 创建和写入。活动接管持锁，另一进程启动时不能回收其权限。
if [[ ! -e $state ]]; then
    [[ $1 != --recover ]] || exit 0
    mkdir -m 0755 "$state" || fail "无法创建临时授权目录"
fi
[[ -d $state && ! -L $state && $(stat -c %u:%a "$state") == 0:755 ]] || fail "临时授权目录不安全"
exec 5<"$state"
flock -n 5 || fail "已有手柄正在接管"
[[ $state -ef /proc/$$/fd/5 ]] || fail "授权状态已改变"
restore || fail "恢复上次接管的权限失败"
if [[ $1 == --recover ]]; then
    rmdir "$state"
    exit 0
fi
cleanup() {
    trap - EXIT
    trap '' HUP INT TERM PIPE
    # 先通知主进程停止映射，再恢复实体设备的访问权限。
    exec 3>&-
    # 正常释放时已收到 EOF。信号中断时短暂等待主进程关闭控制端，不能无限阻塞清理。
    read -r -t 1 -n 1 _ || :
    restore && rmdir "$state" || exit 1
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM PIPE

hid=$1
shift
isolate=
if [[ ${1-} == --hidraw ]]; then
    isolate=1
    shift
fi
if [[ $isolate || $# -gt 0 ]]; then
    [[ $hid =~ ^000[35]:[0-9A-F]{4}:[0-9A-F]{4}\.[0-9A-F]+$ ]] || fail "无效的 HID 标识"
    parent=$(readlink -e "/sys/bus/hid/devices/$hid")
    [[ $parent != */vhci_hcd.*/* ]] || fail "不能授权虚拟手柄"
    joystick=
    for event in "$parent"/input/input*/event*; do
        if udevadm info -q property "$event" | grep -qx 'ID_INPUT_JOYSTICK=1'; then
            joystick=1
            break
        fi
    done
    [[ $joystick ]] || fail "未找到对应的实体手柄"
fi
if ! command -v usbip >/dev/null || ! command -v setfacl >/dev/null || ! command -v fuser >/dev/null; then
    [[ -f /etc/arch-release ]] || fail "请安装 usbip、acl 和 psmisc"
    pacman -S --needed --noconfirm usbip acl psmisc
fi

# 仅授权 SDL 本次确实打不开的节点，先记原值，设备拔插后不复用编号。
for name do
    if [[ $name =~ ^event[0-9]+$ ]]; then
        node=/dev/input/$name
        sys=$(readlink -e "/sys/class/input/$name")
        access=r--
    elif [[ $name =~ ^hidraw[0-9]+$ ]]; then
        node=/dev/$name
        sys=$(readlink -e "/sys/class/hidraw/$name")
        access=rw-
    else
        fail "无效的输入节点"
    fi
    [[ $sys == "$parent/"* && -c $node && ! -L $node ]] || fail "手柄已更换"
    exec 6<"$node"
    pin=/proc/$$/fd/6
    [[ -d $sys && $pin -ef $node ]] || fail "手柄已更换"
    record="$state/$name.$(stat -Lc %d-%i "$pin").acl"
    getfacl -cpnE "$pin" > "$state/pending"
    mv "$state/pending" "$record"
    if grep -q "^user:$uid:.w" "$record"; then access=rw-; fi
    setfacl -m "u:$uid:$access" "$pin"
    getfacl -cpnE "$pin" > "$state/pending"
    mv "$state/pending" "$record.applied"
    exec 6<&-
done
echo OK >&3

if [[ $isolate ]]; then
    read -r -t 15 -n 48 pid fd || exit 0
    [[ $pid =~ ^[1-9][0-9]*$ && $fd =~ ^[0-9]+$ ]] || fail "无效的 hidraw 请求"
    [[ $(stat -c %u "/proc/$pid") == "$uid" ]] || fail "手柄进程不属于授权用户"
    proof=/proc/$pid/fd/$fd
    node=$(readlink "$proof") || fail "手柄句柄已关闭"
    [[ $node =~ ^/dev/hidraw[0-9]+$ && -c $node && ! -L $node ]] || fail "无效的 hidraw 设备"
    sys=$parent/hidraw/${node##*/}
    exec 4<"$node"
    pin=/proc/$$/fd/4
    flock -n 4 || fail "手柄正在被接管"
    [[ $proof -ef $pin && -d $sys && $node -ef $pin ]] || fail "手柄已更换"
    [[ $(stat -Lc %u "$pin") == 0 ]] || fail "hidraw 节点应由 root 持有"
    echo "$sys $(stat -Lc '%d-%i %a' "$pin")" > "$state/pending"
    mv "$state/pending" "$state/raw"
    # 临时规则仅匹配当前内核实例。规则链重新执行时也不能重新开放 hidraw。
    [[ -d /run/udev/rules.d ]] || mkdir -m 0755 /run/udev/rules.d
    echo "ACTION!=\"remove\", SUBSYSTEM==\"hidraw\", KERNEL==\"${node##*/}\", KERNELS==\"$hid\", TAG-=\"uaccess\", MODE:=\"0600\"" > "$state/rule"
    ln -s "$state/rule" "$rule" || fail "临时设备规则名称已被占用"
    udevadm control --reload-rules
    chmod 0600 "$pin"
    udevadm trigger --settle --action=remove "$sys"
    for ((retry=0; retry<20; retry++)); do
        [[ $node -ef $pin && -d $sys ]] || fail "手柄已断开"
        busy=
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
fi

# 固定回环地址，不授权用户写入 vhci_hcd 的控制节点。父进程退出时管道关闭。
while read -r -n 32 port bus; do
    [[ $port =~ ^[1-9][0-9]{0,4}$ && $port -le 65535 && $bus =~ ^[1-9][0-9]{0,9}$ ]] || fail "无效的虚拟手柄端口"
    echo "127.0.0.1 $port $bus-1" >> "$state/ports"
    if timeout 8 usbip --tcp-port "$port" attach -r 127.0.0.1 -b "$bus-1"; then
        echo OK >&3
    else
        echo "虚拟手柄挂接失败" >&3
    fi
done
