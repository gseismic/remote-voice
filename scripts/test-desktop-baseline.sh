#!/usr/bin/env bash
# 阶段 A。默认不打开声卡，显式回录仅使用限定的虚拟设备。
set -euo pipefail
cd "$(dirname "$0")/.."
mode=${1:---fake}
case "$mode:$(uname -s)" in
  --fake:*|--pulse:Linux|--blackhole:Darwin) ;;
  *) echo "用法：$0 [--fake | --pulse (Linux) | --blackhole (macOS)]" >&2; exit 2 ;;
esac
[[ $# -le 1 ]] || exit 2
work=$(mktemp -d "${TMPDIR:-/tmp}/rv-baseline.XXXXXXXX")
pulse_pid=
cleanup() {
  local status=$?
  if [[ -n "$pulse_pid" ]]; then
    if [[ "$status" != 0 ]]; then
      tail -n 12 "$work/pulse.log" >&2
    fi
    kill "$pulse_pid" 2>/dev/null || true
    wait "$pulse_pid" || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT
(cd server && go build -o "$work/relay" ./testdata/desktop-relay)
export RV_TEST_RELAY="$work/relay"
export RV_TEST_AUDIO="$mode"

if [[ "$mode" == --pulse ]]; then
  # 仅向私有服务加载测试节点。不要加载系统配置、真实声卡或桌面默认设备。
  export PULSE_SERVER="unix:$work/native"
  HOME="$work" XDG_CONFIG_HOME="$work" XDG_RUNTIME_DIR="$work" PULSE_RUNTIME_PATH="$work" \
    pulseaudio -n --daemonize=no --exit-idle-time=-1 --use-pid-file=no \
    --load="module-native-protocol-unix socket=$work/native" \
    --load="module-null-sink sink_name=rv_out rate=48000 channels=2" \
    --load="module-remap-source master=rv_out.monitor source_name=rv_in rate=48000 channels=2" \
    >"$work/pulse.log" 2>&1 &
  pulse_pid=$!
  for ((i=0; i<100; i++)); do
    [[ -S "$work/native" ]] && break
    kill -0 "$pulse_pid" 2>/dev/null || break
    sleep 0.05
  done
  if ! HOME="$work" pactl list short sources | grep -qw rv_in; then
    cat "$work/pulse.log" >&2
    exit 1
  fi
  export PULSE_COOKIE="$work/pulse/cookie"
  export ALSA_CONFIG_PATH="$work/alsa.conf"
  cat >"$ALSA_CONFIG_PATH" <<ALSA
# ALSA 枚举提示时需要查询控制卡。仅定义两个虚拟 PCM，不加载系统 PCM 配置。
ctl.hw {
  @args [ CARD ]
  @args.CARD { type string }
  type hw
  card \$CARD
}
pcm.rv_baseline_out {
  type pulse
  server "$PULSE_SERVER"
  device rv_out
  hint { show on description "rv_baseline_out" }
}
pcm.rv_baseline_in {
  type pulse
  server "$PULSE_SERVER"
  device rv_in
  hint { show on description "rv_baseline_in" }
}
ALSA
fi

cd mac-app-tauri
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib \
  relay::baseline::desktop_roundtrip -- --exact --ignored --nocapture | tee "$work/result"
# cargo 在过滤后零用例时也可能成功，避免测试改名后空跑。
grep -Fq 'test result: ok. 1 passed' "$work/result"
