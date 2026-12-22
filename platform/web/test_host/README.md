# Browser keyboard test host

This host runs Solite's actual WASM layout, touch hit testing and text input
with wgpu's no-op device, so it can test browsers on simulators without WebGPU.
It does not test rendering. The input occupies logical coordinates x=20–260,
y=30–80 on the 300×500 test surface.

Build and serve it (requires the WASM target, `wasm-bindgen`, and LLVM tools):

```sh
./platform/web/test_host/build.sh
python3 -m http.server 8002 --directory target/web-keyboard-test
```

For iOS, install XcodeGen, open `http://127.0.0.1:8002/` in Safari on a booted
iPhone or iPad simulator, then run:

```sh
mkdir -p /tmp/solite-keyboard-xcode
xcodegen generate --spec platform/web/test_host/ios/project.yml --project /tmp/solite-keyboard-xcode
xcodebuild -project /tmp/solite-keyboard-xcode/SoliteKeyboardSmoke.xcodeproj \
  -scheme KeyboardSmoke -destination 'platform=iOS Simulator,id=SIMULATOR_ID' \
  -derivedDataPath /tmp/solite-keyboard-xcode-data -parallel-testing-enabled NO test
```

The XCTest rotates to landscape and restores portrait afterward. It checks
seven outside taps, an input tap, and text entry. On iPhone, the landscape
keyboard covers most of the surface, so this test does not check dismissal.

For an Android emulator with a 1080×2400 screen and Chrome installed, rotate
to landscape first:

```sh
adb -s SERIAL shell settings put system accelerometer_rotation 0
adb -s SERIAL shell settings put system user_rotation 1
adb -s SERIAL reverse tcp:8002 tcp:8002
adb -s SERIAL forward tcp:9222 localabstract:chrome_devtools_remote
adb -s SERIAL shell am start -a android.intent.action.VIEW \
  -d 'http://localhost:8002/?test=negative' com.android.chrome
node platform/web/test_host/android_e2e.mjs SERIAL http://localhost:9222
```

The Android script checks Chrome remains in the foreground and that every tap
reaches the test surface. It checks seven outside taps, input focus, text entry,
keyboard dismissal and an outside tap after dismissal. It requires Node.js with
built-in WebSocket support.
