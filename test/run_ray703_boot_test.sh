#!/usr/bin/env bash
set -euo pipefail

# End-to-end test for the disc controller's LOAD button: build a bootable
# disc image with the one-sector boot program in sector 0, track 0, boot it
# with the ray703-load subsystem, and check that the guest printed its banner
# and halted. This is the 706-era boot ritual with the subsystem standing in
# for the operator's finger on the button.

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ROOT_DIR=$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)

EMU_BIN="${EMU_BIN:-$ROOT_DIR/target/debug/emu}"
BOOT_BIN="$ROOT_DIR/test/703/boot.bin"
LOG_FILE="${1:-$SCRIPT_DIR/ray703_boot_test.log}"

if [[ ! -x "$EMU_BIN" ]]; then
    echo "error: emulator binary not found at $EMU_BIN" >&2
    echo "build first with: cargo build" >&2
    exit 1
fi

if [[ ! -f "$BOOT_BIN" ]]; then
    echo "error: boot sector not found at $BOOT_BIN" >&2
    echo "build it with: make -C test ray703-boot" >&2
    exit 1
fi

for tool in script python3; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: '$tool' command is required" >&2
        exit 1
    fi
done

# Wait for a string to appear in the live log rather than sleeping a fixed
# amount -- see run_ray703_demo_test.sh for why.
wait_for() {
    local pattern="$1" tries=0
    while (( tries < 200 )); do
        if grep -q -- "$pattern" "$LOG_FILE" 2>/dev/null; then
            return 0
        fi
        sleep 0.1
        (( tries += 1 ))
    done
    echo "error: timed out waiting for '$pattern' (see $LOG_FILE)" >&2
    return 1
}

WORK=$(mktemp -d)
FIFO=$(mktemp -u)
mkfifo "$FIFO"
: > "$LOG_FILE"
trap 'rm -f "$FIFO"; rm -rf "$WORK"' EXIT

# A platter-sized image with the boot program in sector 0 and nothing else.
# mkdisc703.py enforces the one-sector budget: the LOAD button reads 94 bytes,
# so a program that outgrew it would boot truncated.
DISC_IMG="$WORK/boot-disc.img"
"$ROOT_DIR/tools/mkdisc703.py" "$DISC_IMG" --boot "$BOOT_BIN"

# The fifo is held open for the emulator's whole life -- script(1) types a
# ctrl-d at the guest when it closes -- but nothing is typed: the guest
# boots, prints and halts.
# --no-throttle: a machine runs at its own clock rate unless told otherwise,
# and the harness wants the answer rather than the period.
script -qfec "$EMU_BIN -s ray703-load -r $DISC_IMG --no-throttle" "$LOG_FILE" < "$FIFO" >/dev/null 2>&1 &
EMU_PID=$!
exec 3>"$FIFO"

# The halt is waited for as well as the banner: leaving on the banner can
# reach the emulator before the guest's HLT does.
wait_for '703 BOOT' && wait_for 'stopping, Halted' || true

# Leave through the emulator's console, Ctrl-] and then Ctrl-D: a ctrl-d at
# the machine is the guest's, and script(1) answers a closed stdin with
# exactly that. A guest that halted has taken the emulator with it and
# nobody is reading the fifo, hence the ignored SIGPIPE.
trap '' PIPE
printf '\035\004' >&3 2>/dev/null || true
exec 3>&-
wait "$EMU_PID" || true

if grep -q 'LOAD pressed' "$LOG_FILE" \
    && grep -q '703 BOOT' "$LOG_FILE" \
    && grep -q 'stopping, Halted' "$LOG_FILE"; then
    echo "PASS: ray703 boot test ($EMU_BIN)"
    exit 0
fi

echo "FAIL: ray703 boot test (see $LOG_FILE)" >&2
exit 1
