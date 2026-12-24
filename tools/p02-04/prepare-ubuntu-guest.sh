#!/usr/bin/env bash
# Build disposable experimental media; never install on the host.
set -euo pipefail
umask 077
: "${GITHUB_RUN_ID:?}" "${GITHUB_RUN_ATTEMPT:?}"
[[ "$GITHUB_RUN_ID" =~ ^[0-9]+$ && "$GITHUB_RUN_ATTEMPT" =~ ^[0-9]+$ ]]
script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
out="$1"
mode="${2:-offline}"
[[ "$mode" == offline || "$mode" == private-nic ]]
mkdir -p "$out"
out="$(realpath "$out")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$work"

base=https://cloud-images.ubuntu.com/releases/noble/release-20261213
image=ubuntu-24.04-server-cloudimg-amd64.img
printf 'candidate=ubuntu-server release=20261213 source=%s/%s\n' "$base" "$image"
for name in SHA256SUMS SHA256SUMS.gpg "$image"; do
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --max-time 180 --retry 2 "$base/$name" -o "$name"
done
# A distro-provided trusted keyring, not a public key from the download location.
gpgv --keyring /usr/share/keyrings/ubuntu-cloudimage-keyring.gpg SHA256SUMS.gpg SHA256SUMS
awk -v name="$image" '$2 == name || $2 == "*" name {print}' SHA256SUMS > image.sha256
test "$(wc -l < image.sha256)" -eq 1
sha256sum --check image.sha256
echo "[PASS] dated Ubuntu Server image signature and SHA256"
qemu-img info -f qcow2 --output=json "$image" | python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["format"] == "qcow2" and 0 < v["virtual-size"] <= 16*1024**3 and not v.get("backing-filename")'
# A smaller VHDX allocation block reduces container amplification without changing logical sectors.
qemu-img convert -f qcow2 -O vhdx -o subformat=dynamic,block_size=2097152 "$image" "$out/guest.vhdx"
vhdx_bytes="$(stat -c %s "$out/guest.vhdx")"
printf 'dynamic_vhdx_bytes=%s allocation_block_bytes=2097152 limit_bytes=2147483648\n' "$vhdx_bytes"
if (( vhdx_bytes >= 2147483648 )); then
    echo "[FAIL] dynamic VHDX exceeds experimental media bound"
    exit 1
fi
# compare ignores allocation differences, so independently require equal virtual lengths.
qemu-img info -f qcow2 --output=json "$image" > source-info.json
qemu-img info -f vhdx --output=json "$out/guest.vhdx" > target-info.json
python3 -c 'import json; a=json.load(open("source-info.json")); b=json.load(open("target-info.json")); assert a["virtual-size"] == b["virtual-size"] and not b.get("backing-filename")'
qemu-img compare -q -f qcow2 -F vhdx "$image" "$out/guest.vhdx"
echo "[PASS] QCOW2/VHDX logical sectors and virtual lengths match"
python3 "$script_dir/inspect-ubuntu-media.py" --self-test
python3 "$script_dir/inspect-ubuntu-media.py" --vhdx "$out/guest.vhdx" --require-hyperv-storage

nonce="$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
if [[ "$mode" == offline ]]; then
# The signed source has been verified and compared above. Derive only the
# disposable no-NIC experiment image; never consume this image for LAN tests.
python3 "$script_dir/derive-offline-guest.py" --self-test
python3 "$script_dir/derive-offline-guest.py" --source "$out/guest.vhdx" --destination "$out/offline-derived.vhdx"
mv "$out/offline-derived.vhdx" "$out/guest.vhdx"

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
else
    /usr/bin/python3 "$script_dir/private-guest-seed.py" self-test
    /usr/bin/python3 "$script_dir/private-guest-seed.py" build "$nonce" "$work"
fi
genisoimage -quiet -output "$out/seed.iso" -volid cidata -joliet -rock user-data meta-data network-config
# Verify the actual ISO filesystem, not just the input YAML files.
isoinfo -d -i "$out/seed.iso" | grep -Eiq '^Volume id: cidata[[:space:]]*$'
isoinfo -R -i "$out/seed.iso" -f | sort > entries
printf '/meta-data\n/network-config\n/user-data\n' | diff - entries
for file in meta-data network-config user-data; do
    isoinfo -R -i "$out/seed.iso" -x "/$file" > "$file.extracted"
    cmp "$file" "$file.extracted"
done
if [[ "$mode" == offline ]]; then
/usr/bin/python3 - "$nonce" <<'PY'
import subprocess
import sys
import yaml
def read(name):
    with open(name + ".extracted", encoding="utf-8") as source:
        return yaml.safe_load(source)
assert read("meta-data") == {"instance-id": "lanlink-" + sys.argv[1], "local-hostname": "lanlink-guest"}
assert read("network-config") == {"version": 2, "ethernets": {}}
user = read("user-data")
assert set(user) == {"ssh_pwauth", "disable_root", "package_update", "package_upgrade", "runcmd"}
assert user["ssh_pwauth"] is False and user["disable_root"] is True
assert user["package_update"] is False and user["package_upgrade"] is False
assert len(user["runcmd"]) == 1
command = user["runcmd"][0]
assert len(command) == 3 and command[:2] == ["sh", "-c"]
assert "nonce=" + sys.argv[1] + " os=ubuntu-24.04 kernel=Linux nic=loopback-only" in command[2]
subprocess.run(["sh", "-n", "-c", command[2]], check=True, timeout=5)
PY
else
    /usr/bin/python3 "$script_dir/private-guest-seed.py" verify "$nonce" "$work"
fi
echo "[PASS] CIDATA exact entries, byte equality, expected YAML shape and shell syntax"
cd "$out"
if [[ "$mode" == private-nic ]]; then
    mv guest.vhdx private-guest.vhdx
    mv seed.iso private-seed.iso
    sha256sum private-guest.vhdx private-seed.iso > SHA256SUMS
else
    sha256sum guest.vhdx seed.iso > SHA256SUMS
fi
echo "[PASS] bounded dynamic VHDX and NoCloud seed prepared profile=$mode"
