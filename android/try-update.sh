#!/usr/bin/env bash
# Lets the app update itself on an emulator, only github runs this. The folder
# has this version as old.apk and the next one the way a release would have it.
set -euo pipefail
app=io.github.cheesestrap.app
mkdir -p shots

shot() { adb exec-out screencap -p > "shots/$1.png"; }
version() { adb shell dumpsys package $app | grep -m1 -oE 'versionName=[0-9.]+' | cut -d= -f2; }

python3 "$(dirname "$0")/try-server.py" "$1" > server.log 2>&1 &
trap 'kill %1; cat server.log' EXIT

# that one can have another key
adb uninstall $app
adb install "$1/old.apk"
adb shell appops set $app REQUEST_INSTALL_PACKAGES allow
adb shell appops set --uid $app REQUEST_INSTALL_PACKAGES allow || true
echo "before: $(version)"
adb shell am start -W -n $app/.MainActivity
sleep 25
shot 5-update-offer

# the first button from the top, by its colour
read -r x y < <(python3 - shots/5-update-offer.png <<'P'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
w, h = im.size
wide = [y for y in range(h) if im.getpixel((w // 5, y)) == im.getpixel((w * 4 // 5, y)) == (84, 56, 27)]
print(w // 5, wide[0] + 40)
P
)
adb shell input swipe "$x" "$y" "$x" "$y" 90

asked=no
for _ in $(seq 40); do
    sleep 3
    [ "$(version)" = 99.0.0 ] && break
    adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1 || continue
    spot=$(adb shell cat /sdcard/ui.xml | tr '>' '\n' | grep -iE 'text="(install|update)"' \
        | grep -oE '\[[0-9]+,[0-9]+\]' | tr -d '[]' | tr ',' ' ' | xargs || true)
    [ -n "$spot" ] || continue
    [ $asked = yes ] || shot 6-android-asks
    asked=yes
    read -r a b c d <<< "$spot"
    adb shell input tap $(((a + c) / 2)) $(((b + d) / 2))
done
sleep 5
shot 7-updated
echo "after: $(version), android asked: $asked"
[ "$(version)" = 99.0.0 ]
grep "sent the rest" server.log

# and it still runs
adb shell am start -W -n $app/.MainActivity
sleep 15
shot 8-open-again
adb shell pidof $app
