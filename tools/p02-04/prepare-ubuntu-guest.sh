#!/usr/bin/env bash
# Build disposable offline experimental media; never install on the host.
set -euo pipefail
umask 077
: "${GITHUB_RUN_ID:?}" "${GITHUB_RUN_ATTEMPT:?}"
[[ "$GITHUB_RUN_ID" =~ ^[0-9]+$ && "$GITHUB_RUN_ATTEMPT" =~ ^[0-9]+$ ]]
out="$1"
mkdir -p "$out"
out="$(realpath "$out")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$work"

base=https://cloud-images.ubuntu.com/minimal/releases/noble/release-20261211
image=ubuntu-24.04-minimal-cloudimg-amd64.img
for name in SHA256SUMS SHA256SUMS.gpg "$image"; do
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --max-time 180 --retry 2 "$base/$name" -o "$name"
done
# A distro-provided trusted keyring, not a public key from the download location.
gpgv --keyring /usr/share/keyrings/ubuntu-cloudimage-keyring.gpg SHA256SUMS.gpg SHA256SUMS
awk -v name="$image" '$2 == name || $2 == "*" name {print}' SHA256SUMS > image.sha256
test "$(wc -l < image.sha256)" -eq 1
sha256sum --check image.sha256
echo "[PASS] dated Ubuntu Minimal image signature and SHA256"
qemu-img info -f qcow2 --output=json "$image" | python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["format"] == "qcow2" and 0 < v["virtual-size"] <= 16*1024**3 and not v.get("backing-filename")'
qemu-img convert -f qcow2 -O vhdx -o subformat=dynamic "$image" "$out/guest.vhdx"
test "$(stat -c %s "$out/guest.vhdx")" -lt 2147483648

nonce="$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
printf 'instance-id: lanlink-%s\nlocal-hostname: lanlink-guest\n' "$nonce" > meta-data
printf 'version: 2\nethernets: {}\n' > network-config
cat > user-data <<EOF
#cloud-config
ssh_pwauth: false
disable_root: true
package_update: false
package_upgrade: false
runcmd:
  - [sh, -c, 'test "\$(uname -s)" = Linux && . /etc/os-release && test "\$VERSION_ID" = 24.04 && test "\$(ls -1 /sys/class/net | wc -l)" = 1 && test -e /sys/class/net/lo && printf "\\nLANLINK_GUEST_BOOT nonce=${nonce} os=ubuntu-24.04 kernel=Linux nic=loopback-only\\n" > /dev/ttyS0']
EOF
genisoimage -quiet -output "$out/seed.iso" -volid cidata -joliet -rock user-data meta-data network-config
cd "$out"
sha256sum guest.vhdx seed.iso > SHA256SUMS
echo "[PASS] bounded dynamic VHDX and offline NoCloud seed prepared"
