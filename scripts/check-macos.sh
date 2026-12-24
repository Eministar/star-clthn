#!/bin/bash
# Checks a built macOS app: contains Intel and Apple Silicon code, Intel starts
# on macOS 10.13, the signature is valid and the headless mode answers.
set -euo pipefail
app="$1"
bin="$app/Contents/MacOS/star-clothing-app"
fail() { echo "::error::$1"; exit 1; }

lipo "$bin" -verify_arch x86_64 arm64 || fail "not a universal binary"
plist=$(/usr/libexec/PlistBuddy -c "Print LSMinimumSystemVersion" "$app/Contents/Info.plist")
minos=$(otool -arch x86_64 -l "$bin" | awk '/LC_VERSION_MIN_MACOSX/{f=1} /LC_BUILD_VERSION/{f=1} f&&($1=="version"||$1=="minos"){print $2; exit}')
echo "Info.plist: $plist, x86_64 binary: $minos"
[[ "$plist" == 10.13 ]] || fail "LSMinimumSystemVersion is $plist"
[[ "$minos" == 10.13 || "$minos" == 10.12 ]] || fail "binary requires macOS $minos"

# Every library must exist on 10.13, otherwise the app does not even start.
# Newer ones have to be linked weakly (app/src-tauri/build.rs).
libs=$(otool -arch x86_64 -L "$bin" | tail -n +2)
echo "$libs"
known='AppKit|ApplicationServices|Carbon|Cocoa|ColorSync|CoreFoundation|CoreGraphics|CoreServices|CoreText|CoreVideo|Foundation|IOKit|OSAKit|QuartzCore|Security|SystemConfiguration|WebKit'
bad=$(echo "$libs" | grep -v ', weak)' | grep -vE "/($known)\.framework/|/usr/lib/lib(System\.B|objc\.A|c\+\+\.1|iconv\.2|z\.1)\.dylib" || true)
[[ -z "$bad" ]] || fail "not available on macOS 10.13: $bad"

# Has a replacement for 10.13 (app/src-tauri/src/high_sierra.rs).
if nm -arch x86_64 -u "$bin" | grep -q SecTrustEvaluateWithError; then
  fail "SecTrustEvaluateWithError does not exist on macOS 10.13"
fi

codesign --verify --deep --strict "$app" || fail "invalid code signature"

request='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"check","version":"1"}}}'
for a in arm64 x86_64; do
  if ! arch -$a /usr/bin/true 2>/dev/null; then echo "$a: cannot run here, skipped"; continue; fi
  reply=$( (echo "$request"; sleep 3) | arch -$a "$bin" --mcp-stdio | head -1)
  [[ "$reply" == *serverInfo* ]] || fail "$a: no answer from --mcp-stdio"
  echo "$a: ok"
done
