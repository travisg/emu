#!/usr/bin/env bash
set -euo pipefail

# End-to-end test for the PDP-8/E under OS/8, off a scratch copy of the
# pack: boot by the RK8-E bootstrap, list the system device, write a BASIC
# program, run it and save it; then boot the same pack again, find the file
# in the directory and run it. So it covers the core under a real operating
# system and its BASIC's floating point, the console, the disk control's
# reads, and its writes going through to the image and being there for the
# next boot.
#
# Two more boots are the pack's FORTRAN IV. One types a program into a file
# through PIP, has the F4 compiler, the loader and the run-time system
# compile, link and run it, and checks what it computed. The other starts
# ADVENT under the run-time system and plays into the well house. The
# run-time system takes its keys and prints by interrupt, which neither
# OS/8 nor BASIC does, so these are the test of the interrupt against real
# software; under --fast-io they are also what holds the console to a
# keyboard that keeps its rate and a printer that takes some time.
#
# The pack may be one that has been played on, since writes go through to
# it, so each boot first deletes the files it is about to make and has OS/8
# confirm they are gone: a file left from before cannot stand in for one
# the session failed to write, and ADVENT always asks where its files are
# and builds its database from ADVENT.TX, as on the pack as distributed.
#
# The sessions are config files: the machine's settings, then the debug
# port's commands, each wait a failure if what it waits for does not come
# (docs/running.md, config files). The emulator's exit status is the verdict.
#
# Needs disks/pdp8-os8.rk05 (tools/fetch-roms.py), so it is not run in CI.
#
# PDP8_OS8_PANEL=1 runs it all with both front panels attached, and
# PDP8_OS8_VT100=1 with the console on the VT100's screen. PDP8_OS8_CPU=8i
# runs it on the PDP-8/I's processor, =6120 on that, and PDP8_OS8_EAE=on with the extended
# arithmetic element.
#
# Controls, each of which must FAIL:
#   PDP8_OS8_CONTROL=answer    expect 6*7 to be 43
#   PDP8_OS8_CONTROL=readonly  the pack cannot be written, so the save is
#                              refused and the second boot finds no file
#   PDP8_OS8_CONTROL=blank     a pack of zeros, which never boots

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ROOT_DIR=$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)
EMU_BIN="${EMU_BIN:-$ROOT_DIR/target/debug/emu}"
PACK="${PACK:-$ROOT_DIR/disks/pdp8-os8.rk05}"
LOG_FILE="${1:-$SCRIPT_DIR/pdp8_os8_test.log}"
CONTROL="${PDP8_OS8_CONTROL:-}"

if [[ ! -x "$EMU_BIN" ]]; then
    echo "error: emulator binary not found at $EMU_BIN (cargo build)" >&2
    exit 1
fi
if [[ ! -f "$PACK" ]]; then
    echo "error: no pack at $PACK (tools/fetch-roms.py)" >&2
    exit 1
fi

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
cp "$PACK" "$WORK/pack.rk05"
chmod u+w "$WORK/pack.rk05"
ANSWER=42
case "$CONTROL" in
    answer) ANSWER=43 ;;
    readonly) chmod a-w "$WORK/pack.rk05" ;;
    blank) head -c 2048 /dev/zero > "$WORK/pack.rk05" ;;
    "") ;;
    *) echo "error: unknown PDP8_OS8_CONTROL=$CONTROL" >&2; exit 1 ;;
esac

# PDP8_OS8_PANEL=1 runs the same sessions on the panel machine, the window
# on SDL's dummy driver: every memory cycle through the lamps' tap.
PANEL=""
if [[ -n "${PDP8_OS8_PANEL:-}" ]]; then
    PANEL=$'panel = on\npanel8e = on'
    export SDL_VIDEODRIVER=dummy SDL_RENDER_DRIVER=software
fi

VT100=""
if [[ -n "${PDP8_OS8_VT100:-}" ]]; then
    VT100="vt100 = on"
    export SDL_VIDEODRIVER=dummy SDL_RENDER_DRIVER=software
fi

CPU="${PDP8_OS8_CPU:-8e}"
EAE="${PDP8_OS8_EAE:-off}"

settings() {
    printf 'machine pdp8\ncpu = %s\neae = %s\nrk0 = %s\nfast-io = on\n%s\n%s\nrun\ntimeout 30\n' \
        "$CPU" "$EAE" "$WORK/pack.rk05" "$PANEL" "$VT100"
}

# The first boot: the system device's directory, then a program written,
# run and saved.
{
    settings
    cat <<EOF
wait out OS/8
wait out \\r\\n.
key DEL EMUT.BA\\r
wait out FILES DELETED:
wait out \\r\\n.
key DEL EMUT.BA\\r
wait out NO FILES OF THE FORM: EMUT.BA
wait out \\r\\n.
key DIR SYS:\\r
wait out BASIC .UF
wait out FREE BLOCKS
wait out \\r\\n.
key R BASIC\\r
wait out NEW OR OLD--
key NEW\\r
wait out FILE NAME--
key EMUT\\r
wait out READY
key 10 PRINT 6*7,SQR(2)\\r
key 20 END\\r
key RUN\\r
wait out  $ANSWER
wait out 1.41421
wait out READY
key SAVE\\r
wait out READY
key BYE\\r
wait out \\r\\n.
kill
EOF
} > "$WORK/first.cfg"

# The second: the file is in the directory, and loads and runs.
{
    settings
    cat <<EOF
wait out \\r\\n.
key DIR EMUT.BA\\r
wait out EMUT  .BA
wait out \\r\\n.
key R BASIC\\r
wait out NEW OR OLD--
key OLD\\r
wait out FILE NAME--
key EMUT\\r
wait out READY
key RUN\\r
wait out  $ANSWER
kill
EOF
} > "$WORK/second.cfg"

# FORTRAN IV: a program typed into a file through PIP, then compiled,
# loaded and run by one command. PIP takes the file until control-Z, and
# closes it when the next command line begins. EXE leaves the loaded program
# beside the source, so both go first.
{
    settings
    cat <<EOF
wait out \\r\\n.
key DEL EMUF.FT,EMUF.LD\\r
wait out FILES DELETED:
wait out \\r\\n.
key DEL EMUF.FT,EMUF.LD\\r
wait out NO FILES OF THE FORM: EMUF.FT
wait out NO FILES OF THE FORM: EMUF.LD
wait out \\r\\n.
key R PIP\\r
wait out *
key EMUF.FT<TTY:\\r
wait quiet 1000
key       WRITE (4,10)\\r
key 10    FORMAT (' FORTRAN IV SAYS')\\r
key       Y = SQRT(2.0)\\r
key       DO 30 I=1,3\\r
key       Z = Y**I\\r
key 30    WRITE (4,20) I, Z\\r
key 20    FORMAT (' POWER',I2,' IS',F10.6)\\r
key       END\\r
key \\x1a
wait out ^Z
wait out \\r\\n*
key \\x03
wait out \\r\\n.
key EXE EMUF.FT\\r
wait out FORTRAN IV SAYS
wait out POWER 1 IS  1.41421
wait out POWER 2 IS  2.00000
wait out POWER 3 IS  2.82842
wait out \\r\\n.
kill
EOF
} > "$WORK/fortran.cfg"

# ADVENT, under the FORTRAN IV run-time system: its four files from where
# it looks by default, no instructions, and into the building. ADVENT.IN
# holds the answers to its questions and ATEXT.DA and AINDX.DA the database
# it builds from ADVENT.TX, so with them gone it does both.
{
    settings
    cat <<EOF
wait out \\r\\n.
key DEL ADVENT.IN,ATEXT.DA,AINDX.DA\\r
wait out FILES DELETED:
wait out \\r\\n.
key DEL ADVENT.IN,ATEXT.DA,AINDX.DA\\r
wait out NO FILES OF THE FORM: ADVENT.IN
wait out NO FILES OF THE FORM: ATEXT.DA
wait out NO FILES OF THE FORM: AINDX.DA
wait out \\r\\n.
key R FRTS\\r
wait out *
key ADVENT\\x1b
wait out (ATEXT.DA) >
key \\r
wait out (AINDX.DA) >
key \\r
wait out (ASAVE.DA) >
key \\r
wait out (ADVENT.TX) >
key \\r
timeout 300
wait out Would you like instructions?
wait out >
key NO\\r
wait out small brick building
wait out >
key EAST\\r
wait out There is a shiny brass lamp nearby.
wait out >
key TAKE LAMP\\r
wait out Taken.
wait out >
key INVENTORY\\r
wait out Brass Lantern
kill
EOF
} > "$WORK/advent.cfg"

: > "$LOG_FILE"
for boot in first second fortran advent; do
    if ! "$EMU_BIN" "$WORK/$boot.cfg" --no-throttle < /dev/null >> "$LOG_FILE" 2>&1; then
        echo "FAIL: pdp8 os/8 test: the $boot boot (see $LOG_FILE)"
        tail -3 "$LOG_FILE" | tr '\r' '\n' | grep -v '^$' | tail -2
        exit 1
    fi
done

# the pack the session wrote to is not the one it was copied from, which
# has not changed under it
if cmp -s "$PACK" "$WORK/pack.rk05"; then
    echo "FAIL: pdp8 os/8 test: the save never reached the pack's image"
    exit 1
fi
echo "PASS: pdp8 os/8 test (cpu $CPU, eae $EAE, $EMU_BIN)"
