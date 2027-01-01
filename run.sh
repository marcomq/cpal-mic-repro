#!/bin/sh
# ./run.sh build [fix]   builds build/repro.apk
# ./run.sh phone         installs it on the phone of ANDROID_SERIAL, runs it and removes it again
set -eu
cd "$(dirname "$0")"
SDK="${ANDROID_HOME:-/opt/homebrew/share/android-commandlinetools}"
TOOLS="$SDK/build-tools/36.1.0"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$SDK/ndk/29.0.14206865}"
APP=com.example.cpalmicrepro

case "${1:-}" in
build)
    mkdir -p build
    cargo ndk -t arm64-v8a --platform 26 -o build/lib build --release ${2:+--features "$2"}
    "$TOOLS/aapt2" link -o build/raw.apk --manifest AndroidManifest.xml -I "$SDK/platforms/android-35/android.jar"
    (cd build && zip -q raw.apk lib/arm64-v8a/libcpal_mic_repro.so)
    "$TOOLS/zipalign" -f -P 16 4 build/raw.apk build/repro.apk
    # A throwaway key, only so that Android accepts the package.
    [ -f build/debug.jks ] || keytool -genkeypair -keystore build/debug.jks -storepass android -alias debug \
        -keyalg RSA -validity 10000 -dname CN=debug 2>/dev/null
    "$TOOLS/apksigner" sign --ks build/debug.jks --ks-pass pass:android build/repro.apk
    ;;
phone)
    : "${ANDROID_SERIAL:?set it to a serial from adb devices}"
    adb install -r build/repro.apk
    trap 'adb uninstall $APP >/dev/null' EXIT
    since=$(adb shell date +%s.000)
    adb shell am start -W -n $APP/android.app.NativeActivity >/dev/null
    echo "Allow the microphone on the phone. Running, a good minute with the fix, half without. Keep the screen on."
    for _ in $(seq 45); do
        sleep 4
        adb logcat -d -v raw -T "$since" -s RustStdoutStderr:* >build/log.txt
        if grep -q '^DONE' build/log.txt; then
            cat build/log.txt
            exit 0
        fi
    done
    cat build/log.txt
    echo "It did not finish." >&2
    exit 1
    ;;
*) sed -n 2,3p "$0"; exit 2 ;;
esac
