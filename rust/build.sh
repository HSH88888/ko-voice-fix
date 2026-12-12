#!/bin/sh
# ko-voice-fix 교정 엔진(.so) 빌드 — 폰(arm64-v8a)용.
#
#   sh rust/build.sh            # 모델 확인 + 폰용 libkvf.so (app/src/main/jniLibs/arm64-v8a)
#   sh rust/build.sh --models   # .kvf 모델 4종만 다시 만든다
#   sh rust/build.sh --test     # 컴퓨터에서 단위 시험
#   sh rust/build.sh --host     # 컴퓨터(x86_64)용 libkvf.so — C 다리를 그대로 확인할 때
#
# 외부 크레이트를 쓰지 않는다. JNI 다리는 C(jni.h)로 쓰고, Rust 는 staticlib 으로 만들어
# 두 조각을 NDK clang 으로 직접 이어 붙인다 — Gradle·NDK 빌드 설정 없이 cargo + clang 만 쓴다.
set -eu
cd "$(dirname "$0")"
ROOT=$(cd .. && pwd)

SDK=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-/workspace/toolchain/android-sdk}}
NDK=${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-}}
if [ -z "$NDK" ]; then
    for d in "$SDK"/ndk/*; do
        [ -d "$d" ] && NDK=$d
    done
fi
API=26
HOST_LINKER=${HOST_LINKER:-}
if [ -z "$HOST_LINKER" ]; then
    if command -v cc >/dev/null 2>&1; then HOST_LINKER=cc
    elif [ -x /workspace/toolchain/cc-gnu.sh ]; then HOST_LINKER=/workspace/toolchain/cc-gnu.sh
    else HOST_LINKER=cc
    fi
fi

export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo}
export RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
export PATH="$CARGO_HOME/bin:$PATH"
WORK="$ROOT/build-tmp"

models() {
    echo "==> .kvf 모델 4종 (100KB / 200KB / 1MB / 2MB)"
    cargo run --release -p kvf-modelgen
}

if [ "${1:-}" = "--models" ]; then
    models
    exit 0
fi

if [ "${1:-}" = "--test" ]; then
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$HOST_LINKER" cargo test
    exit 0
fi

if [ "${1:-}" = "--host" ]; then
    mkdir -p "$ROOT/build/host-lib" "$WORK"
    JDK=${JAVA_HOME:-/workspace/toolchain/jdk-17.0.21.1+2}
    JNI_INC="$JDK/include"
    WRAP="$WORK/host-clang.sh"
    printf '#!/bin/sh\nexec %s "$@"\n' "$HOST_LINKER" > "$WRAP"
    chmod +x "$WRAP"
    "$WRAP" -O2 -fPIC -c engine/jni_shim.c -o "$WORK/jni_shim_host.o" \
        -I engine/include -I "$JNI_INC" -I "$JNI_INC/linux"
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$HOST_LINKER" \
        cargo build -p ko-voice-fix-engine --release
    # 일부 환경(예: zig cc)은 Rust 의 예외 풀기(libunwind)를 자동으로 붙여 주지 않는다
    "$WRAP" -shared -o "$ROOT/build/host-lib/libkvf.so" \
        "$WORK/jni_shim_host.o" target/release/libko_voice_fix.a \
        -Wl,--gc-sections -Wl,--version-script=engine/exports.map -s -lunwind \
    || "$WRAP" -shared -o "$ROOT/build/host-lib/libkvf.so" \
        "$WORK/jni_shim_host.o" target/release/libko_voice_fix.a \
        -Wl,--gc-sections -Wl,--version-script=engine/exports.map -s
    echo "==> 컴퓨터용: $ROOT/build/host-lib/libkvf.so"
    exit 0
fi

# ── 폰(arm64-v8a) ───────────────────────────────────────────────────────
if [ -z "$NDK" ] || [ ! -d "$NDK" ]; then
    echo "!! NDK 를 찾지 못했습니다. ANDROID_NDK_HOME 을 지정하세요 (예: \$ANDROID_HOME/ndk/27.2.12479018)" >&2
    exit 1
fi
NDK_BIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64"
SYSROOT="$NDK_BIN/sysroot"
ABIS=${KOVF_ABIS:-arm64-v8a}
OUT=""
for ABI in $ABIS; do
    case "$ABI" in
        arm64-v8a) TRIPLE=aarch64-linux-android ;;
        x86_64)    TRIPLE=x86_64-linux-android ;;
        *) echo "!! 모르는 ABI: $ABI"; exit 1 ;;
    esac
    OUT="$ROOT/app/src/main/jniLibs/$ABI"
    mkdir -p "$WORK" "$OUT"
    CC_WRAP="$WORK/$TRIPLE-clang.sh"
    printf '#!/bin/sh\nexec "%s" --target=%s%s --sysroot="%s" "$@"\n' \
        "$NDK_BIN/bin/clang" "$TRIPLE" "$API" "$SYSROOT" > "$CC_WRAP"
    chmod +x "$CC_WRAP"

    echo "==> [$ABI] 1/3 C 다리 (jni_shim.c)"
    "$CC_WRAP" -O2 -fPIC -c engine/jni_shim.c -o "$WORK/jni_shim-$ABI.o" -I engine/include

    echo "==> [$ABI] 2/3 Rust 엔진 (staticlib, $TRIPLE)"
    UPPER=$(echo "$TRIPLE" | tr 'a-z-' 'A-Z_')
    export "CARGO_TARGET_${UPPER}_LINKER=$CC_WRAP"
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$HOST_LINKER"
    cargo build -p ko-voice-fix-engine --release --target "$TRIPLE"
    AR=target/$TRIPLE/release/libko_voice_fix.a
    [ -f "$AR" ] || { echo "!! $AR 가 없습니다"; exit 1; }

    echo "==> [$ABI] 3/3 .so 로 잇기"
    "$CC_WRAP" -shared -o "$OUT/libkvf.so" "$WORK/jni_shim-$ABI.o" "$AR" \
        -Wl,--no-undefined -Wl,-z,max-page-size=16384 \
        -Wl,--gc-sections -Wl,--version-script=engine/exports.map \
        -llog -ldl -lm -s
    echo "==> [$ABI] 완료: $OUT/libkvf.so ($(wc -c < "$OUT/libkvf.so") bytes)"
done
