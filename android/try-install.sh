#!/usr/bin/env bash
# Lets the app install roblox on a fresh emulator, only github runs this.
set -euo pipefail
app=io.github.cheesestrap.app
roblox=com.roblox.client
mkdir -p shots

shot() { adb exec-out screencap -p > "shots/$1.png"; }
version() { adb shell dumpsys package $roblox | grep -m1 -oE 'versionName=.*' || true; }

adb install "$1"
adb shell appops set $app REQUEST_INSTALL_PACKAGES allow
adb shell am start -W -n $app/.MainActivity
sleep 25
shot 1-offer

# the topmost button, by its colour
read -r x y < <(python3 - shots/1-offer.png <<'P'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
w, h = im.size
wide = [y for y in range(h) if im.getpixel((w // 5, y)) == im.getpixel((w * 4 // 5, y)) == (84, 56, 27)]
print(w // 5, wide[0] + 40)
P
)
adb shell input swipe "$x" "$y" "$x" "$y" 90
sleep 4
shot 2-downloading

for _ in $(seq 120); do
    sleep 3
    adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1 || continue
    spot=$(adb shell cat /sdcard/ui.xml | tr '>' '\n' | grep -E 'text="(Install|INSTALL)"' \
        | grep -oE '\[[0-9]+,[0-9]+\]' | tr -d '[]' | tr ',' ' ' | xargs || true)
    [ -n "$spot" ] && break
done
shot 3-android-asks
read -r a b c d <<< "$spot"
adb shell input tap $(((a + c) / 2)) $(((b + d) / 2))

for _ in $(seq 40); do
    sleep 3
    [ -n "$(version)" ] && break
done
sleep 4
shot 4-done
echo "installed: $(version)"
adb shell dumpsys package $roblox | grep -E 'installerPackageName|primaryCpuAbi'
adb shell "ls -A /data/data/$app/cache" 2>/dev/null || true
adb logcat -d | grep -E 'FATAL EXCEPTION|panicked' && exit 1
[ -n "$(version)" ]
