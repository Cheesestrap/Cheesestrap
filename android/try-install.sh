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
# newer ones keep this for the uid
adb shell appops set --uid $app REQUEST_INSTALL_PACKAGES allow || true
adb shell am start -W -n $app/.MainActivity
# the first start of an emulator is slow, something may still hang in front
for _ in $(seq 10); do
    sleep 10
    adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1 || true
    adb shell cat /sdcard/ui.xml | grep -q "responding" || break
    adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS > /dev/null || true
    adb shell input keyevent KEYCODE_BACK
    adb shell am start -W -n $app/.MainActivity
done

# the big button, by its colour. the internet of the emulator can come late, the
# app looks again by itself
find_button() {
    python3 - shots/1-offer.png <<'P'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
w, h = im.size
wide = [y for y in range(h) if im.getpixel((w // 5, y)) == im.getpixel((w * 4 // 5, y)) == (255, 201, 60)]
if wide:
    print(w // 5, wide[0] + 40)
P
}
for _ in $(seq 12); do
    sleep 10
    shot 1-offer
    spot=$(find_button)
    [ -n "$spot" ] && break
    echo "nothing to install yet"
done
read -r x y <<< "$spot"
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
# it is there before android is really done with it
sleep 40
shot 4-done
echo "installed: $(version)"
adb shell dumpsys package $roblox | grep -E 'installerPackageName|primaryCpuAbi'
adb shell "ls -A /data/data/$app/cache" 2>/dev/null || true
adb logcat -d | grep -E -A8 'FATAL EXCEPTION|panicked' || true
adb logcat -d | grep -A1 'FATAL EXCEPTION' | grep -q "Process: $app" && exit 1
[ -n "$(version)" ]
