#!/usr/bin/env bash
# Kill only our own isolated test VM. No host mount, network or KVM access.
set -euo pipefail
case "${1:-ha}" in
    ha)
        fixture=tests/fixtures/power-guest.sh
        phases=(open staging acknowledged recovered reused final)
        ;;
    standalone)
        fixture=tests/fixtures/power-standalone.sh
        phases=(open staging acknowledged final)
        ;;
    *) echo 'Usage: tests/power-loss.sh [ha|standalone]' >&2; exit 2;;
esac
kernel=${KERNEL:-work/resident/kernel}
[[ -f $kernel && -r $kernel ]] || { echo "Set KERNEL to a readable x86-64 bzImage" >&2; exit 2; }
kernel=$(realpath -- "$kernel")
mkdir -p work/resident
dir=$(mktemp -d "$PWD/work/resident/power.XXXXXXXX")
echo "Power test evidence in $dir"
root=$dir/root
mkdir -p "$root"/{bin,dev,proc,sys,disk}
cp /bin/busybox "$root/bin/"
cp target/release/tenuma "$root/tenuma"
loader=/lib64/ld-linux-x86-64.so.2
"$loader" --list "$root/tenuma" >"$dir/libraries"
cp -L --parents "$loader" "$root"
while read -r library; do
    cp -L --parents "$library" "$root"
done < <(awk '/=> \// {print $3}' "$dir/libraries")
cp "$fixture" "$root/init"
chmod +x "$root/init"
touch "$root/oracle-power-guest"
(cd "$root"; find . -print0 | cpio --quiet --owner=0:0 -o -0 -H newc >"$dir/init.cpio")
truncate -s 128M "$dir/disk.raw"
mkfs.ext4 -q -F "$dir/disk.raw"
guest=''
cut_power() {
    if [[ -n $guest ]]; then
        kill -KILL "$guest" 2>/dev/null || true
        wait "$guest" 2>/dev/null || true
        guest=''
    fi
}
trap cut_power EXIT
trap 'exit 1' INT TERM
ulimit -v 4194304
for phase in "${phases[@]}"; do
    log=$dir/$phase.log
    : >"$log"  # The parent can poll before the child redirects its output.
    (cd "$dir"
     exec qemu-system-x86_64 -machine q35,accel=tcg -cpu max -smp 2 -m 512M \
        -nodefaults -no-reboot -display none -serial stdio -nic none \
        -drive "file=disk.raw,format=raw,if=virtio,cache=none" \
        -kernel "$kernel" -initrd init.cpio \
        -append "console=ttyS0 quiet panic=1 oracle_phase=$phase") >"$log" 2>&1 &
    guest=$!
    end=$((SECONDS + 60))
    until grep -Eq "^POWER_MARK $phase[[:space:]]*$" "$log"; do
        if ! kill -0 "$guest" 2>/dev/null || grep -q GUEST_FAILURE "$log" || ((SECONDS >= end)); then
            tail -35 "$log" >&2
            exit 1
        fi
        sleep 0.02
    done
    kill -KILL "$guest"
    status=0
    wait "$guest" 2>/dev/null || status=$?
    guest=''
    test "$status" = 137
    grep -E '^(VERIFIED|BLOCKED|POWER_MARK)' "$log"
    echo "SIGKILL guest phase=$phase status=$status"
done
if [[ ${1:-ha} = standalone ]]; then
    echo 'PASS standalone guest resets with open transactions, abandoned staging and acknowledged commits'
else
    echo 'PASS guest resets during an open write, staged and acknowledged commits on new and reused slots'
fi
