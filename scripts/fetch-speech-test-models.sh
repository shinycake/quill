#!/usr/bin/env bash
# Download the speech models the ignored tests in src/dictation/speech_tests.rs
# need, into target/speech-models (or $QUILL_SPEECH_MODELS).
#
# They come from the tinyasr repository at the commit vendored in
# third_party/tinyasr, each checked by its SHA-256. Only these tests use this:
# the app gets its models from Telegram, through TDLib.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${QUILL_SPEECH_MODELS:-$ROOT/target/speech-models}"
COMMIT=ded454fb883c967cbb970a866170ada4b7f85fc9
mkdir -p "$OUT"

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

# The .part file is written over by the next run when this one fails.
fetch() {
  local name="$1" want="$2" got
  if [ -f "$OUT/$name" ] && [ "$(sha256 "$OUT/$name")" = "$want" ]; then
    echo "$name is there"
    return
  fi
  curl -fsSL --retry 3 "https://raw.githubusercontent.com/dkaraush/tinyasr/$COMMIT/models/$name.gz" \
    | gzip -dc > "$OUT/$name.part"
  got="$(sha256 "$OUT/$name.part")"
  if [ "$got" != "$want" ]; then
    echo "error: $name has SHA-256 $got, expected $want" >&2
    exit 1
  fi
  mv "$OUT/$name.part" "$OUT/$name"
  echo "$name downloaded"
}

fetch en-es-it-pt.tzf 93d31b5893148bc52012611ad0075fd84d1b51eee5b32bac8fca39fa1c8afdf3
fetch silero_vad.onnx f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31
fetch tinylid.bin fd4535843d26625a3267b5ca269e145007c62188da718672930bb409653e64bc
fetch tinypar.tpar 0a1d94dd4580a67ba3a38946ff66681e2640bf02e411604410a12b6103896ac9
