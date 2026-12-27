# vim: ts=4:sw=4:expandtab:

AS        := as6809
ASFLAGS   := -gloaxff
LINK      := aslink
LINKFLAGS := -ni

# ihex -> flat binary. The libihex submodule (and its ihextobin) went with the
# C++ tree; objcopy does the same job for a contiguous image.
OBJCOPY   := objcopy

.PHONY: all clean pdp8-os8-test launcher-test altair680-basic-test altair680-irq-test altair8800-basic-test altair8800-cpm-test altair8800-irq-test basic6809-test kaypro-zex-test rc2014-basic-test rc2014-cpm-test rc2014-ctc-test rc2014-zex-test snapshot-test

# The 6809 sources, all built in place under 6809/. memtest is the only one
# meant to run; the other two exist to be assembled. README.md says which is
# which.
M6809 := 6809

all: $(M6809)/memtest.bin $(M6809)/t6809.ihx $(M6809)/addressing.ihx

# Assemble: <stem>.asm -> <stem>.rel (side-effects: .lst, .rst)
%.rel: %.asm
	$(AS) $(ASFLAGS) $*

# Link: <stem>.rel -> <stem>.ihx
%.ihx: %.rel
	$(LINK) $(LINKFLAGS) $*

# memtest needs the -u flag to update the listing with absolute addresses
$(M6809)/memtest.ihx: $(M6809)/memtest.rel
	$(LINK) -niu $(basename $@)

# Convert ihex to flat binary. objcopy starts the output at the lowest address
# in the image, which for memtest.asm is its 0xc000 origin.
$(M6809)/memtest.bin: $(M6809)/memtest.ihx
	$(OBJCOPY) -I ihex -O binary $< $@

clean:
	rm -f $(M6809)/*.rel $(M6809)/*.lst $(M6809)/*.rst $(M6809)/*.ihx $(M6809)/*.bin
	rm -f 703/demo.lst 703/basic.lst 703/fbasic.lst 703/disc.lst 703/boot.lst 703/tape.lst
	rm -f 703/boot.bin 703/tape.bin 703/listings/loader.bin
	rm -f *.log

basic6809-test:
	./run_basic6809_lang_test.py

# The launcher on a pty: bare emu opens the menu, the choice runs, the
# terminal comes back as it was. Its only guest is the 703 demo.
# The PDP-8/E under OS/8, off a scratch copy of its pack.
pdp8-os8-test:
	./run_pdp8_os8_test.sh

launcher-test: ray703-demo
	./run_launcher_test.py

# The 6800's IRQ and the Altair 680's ACIA: the harness writes the program
# into RAM under a monitor image it makes itself, so this needs nothing
# fetched.
altair680-irq-test:
	./run_altair680_irq_test.py

# 680 BASIC loaded off its paper tape through the prom monitor, and a
# program run on it. Needs roms/mits680b/mits680b.bin and basic680.s19
# (tools/fetch-roms.py).
altair680-basic-test:
	./run_altair680_basic_test.py

# The 8080's interrupt and the Altair 8800's 2SIO, the same shape: a
# program in a memory image the harness makes.
altair8800-irq-test:
	./run_altair8800_irq_test.py

# 8K BASIC 4.0 loaded off its paper tape through the 2SIO bootstrap, and a
# program run on it. Needs roms/altair8800/basic8k40.tap (tools/fetch-roms.py).
altair8800-basic-test:
	./run_altair8800_basic_test.py

# CP/M 2.2 booted off the 88-DCDD floppies by the disk boot loader PROM,
# MBASIC run off drive A and a file saved on drive B. Needs
# roms/altair8800/dbl.hex and disks/altair8800-cpm.dsk (tools/fetch-roms.py).
altair8800-cpm-test:
	./run_altair8800_cpm_test.py

# Save states: snapshot a machine with a device mid-flight, move it on,
# restore, and require the same state and output again. SNAPSHOT_MACHINES
# picks the machines; the default needs nothing fetched, only the 703
# guests and REX's modules built.
snapshot-test: ray703
	$(MAKE) -C ../rex build/rex.bin modules >/dev/null
	./run_snapshot_test.py

# The Z80 exercisers on the Kaypro. Needs the Kaypro ROMs, the stock floppy
# and disks/cpm/zex*.com (all from tools/fetch-roms.py), cpmtools, and the
# release binary if it is to finish in minutes rather than an hour.
kaypro-zex-test:
	./run_kaypro_zex_test.py

# The RC2014 factory rom into BASIC over the debug port, with the SIO
# interrupt handler under a breakpoint. Needs roms/rc2014/24886009.BIN
# (tools/fetch-roms.py).
rc2014-basic-test:
	./run_rc2014_basic_test.py

# CP/M off the compact flash card, on a scratch copy of it. Needs the rom
# and disks/rc2014-cf.img (tools/fetch-roms.py).
rc2014-cpm-test:
	./run_rc2014_cpm_test.py

# IM 2 and the CTC: the harness writes the program into RAM under a rom of
# zeros it makes itself, so this needs nothing fetched.
rc2014-ctc-test:
	./run_rc2014_ctc_test.py

# The Z80 exercisers under the RC2014's CP/M: the card, disks/cpm/zex*.com
# and cpmtools (with diskdefs here for the card's geometry), and the
# release binary for the same reason as the Kaypro's.
rc2014-zex-test:
	./run_rc2014_zex_test.py

# --- Raytheon 703 ---------------------------------------------------------
# The 703's own assembler (SYM II) survives only as scans, so the demo image is
# built by tools/asm703.py. The output goes straight to roms/703, which is
# where the registry's default_rom points; the contents of roms are gitignored,
# so nothing generated lands in git.
ASM703       := ../tools/asm703.py
# What the assembler warns of is a mistake here: the build stops on one.
ASM          := $(ASM703) --werror
MKDISC703    := ../tools/mkdisc703.py
RAY703_ROMS  := ../roms/703
RAY703_DISKS := ../disks

.PHONY: ray703 ray703-demo ray703-tape ray703-basic ray703-fbasic ray703-disc ray703-boot ray703-test ray703-basic-test ray703-fbasic-test ray703-disc-test ray703-boot-test ray703-dis-test ray703-asm-test ray703-diag-test ray703-math-test ray703-fortran-test ray703-sym-test ray703-disasm ray703-disasm-test ray703-listings ray703-verify ray703-xray-test ray703-punch-test ray703-initload-test ray703-edit-test ray703-boot-disc ray703-blank-disc

ray703: ray703-demo ray703-tape ray703-basic ray703-fbasic ray703-disc ray703-boot ray703-listings

ray703-demo: $(RAY703_ROMS)/demo.bin

$(RAY703_ROMS)/demo.bin: 703/demo.asm $(ASM703)
	@mkdir -p $(RAY703_ROMS)
	$(ASM) $< -o $@ -l 703/demo.lst

# Exercises the 74601 disc: write, read back, verify, report on the teletype.
ray703-disc: $(RAY703_ROMS)/disc.bin

$(RAY703_ROMS)/disc.bin: 703/disc.asm $(ASM703)
	@mkdir -p $(RAY703_ROMS)
	$(ASM) $< -o $@ -l 703/disc.lst

# The boot sector for the disc controller's LOAD button. It must fit in the
# one sector the button reads -- 47 words, 94 bytes -- so the build enforces it.
# It runs only from a platter (ray703-boot-disc), so it stays beside its
# source rather than in roms/703, where everything is a core image that runs.
ray703-boot: 703/boot.bin

703/boot.bin: 703/boot.asm $(ASM703)
	$(ASM) $< -o $@ -l 703/boot.lst
	@size=$$(wc -c < $@); if [ $$size -gt 94 ]; then \
		echo "error: boot.bin is $$size bytes; the LOAD button reads one 94-byte sector"; \
		rm -f $@; exit 1; fi

# Tiny BASIC, the reason the emulator has hardware multiply/divide.  Three
# files, one deck: basic.asm is the machine (workspace, section layout),
# btty.asm its teletype driver and bcore.asm the interpreter -- which rex/
# also assembles, behind its own wrapper, into REX.
ray703-basic: $(RAY703_ROMS)/basic.bin

BASIC_DECK  := 703/basic.asm 703/btty.asm 703/bcore.asm

$(RAY703_ROMS)/basic.bin: $(BASIC_DECK) $(ASM703)
	@mkdir -p $(RAY703_ROMS)
	$(ASM) $(BASIC_DECK) -o $@ -l 703/basic.lst

# The same interpreter with floating point: Raytheon's arithmetic (mlib.asm)
# and what BASIC needs around it (fpbas.asm) in a page of their own.  The
# macros are REX's.
ray703-fbasic: $(RAY703_ROMS)/fbasic.bin

FBASIC_DECK := 703/fbasic.asm 703/btty.asm ../rex/rexmac.asm 703/mlib.asm 703/fpbas.asm 703/bcore.asm

$(RAY703_ROMS)/fbasic.bin: $(FBASIC_DECK) $(ASM703)
	@mkdir -p $(RAY703_ROMS)
	$(ASM) $(FBASIC_DECK) -o $@ -l 703/fbasic.lst

# tape.asm is punched rather than loaded: the .tape is what the ray703-ptb
# subsystem feeds through the paper tape reader. The .bin is only a build
# by-product, kept beside the listing.
ray703-tape: $(RAY703_ROMS)/tape.tape

$(RAY703_ROMS)/tape.tape: 703/tape.asm $(ASM703)
	@mkdir -p $(RAY703_ROMS)
	$(ASM) $< -o 703/tape.bin -t $@ -l 703/tape.lst

# --- the transcribed period software -------------------------------------
# X-RAY EXEC, the relocating loader, the initial loader and the program
# editor, from the hand transcriptions of their assembly listings in
# 703/listings. Every card that generated a word
# printed its own absolute address beside it, so a listing already *is* a core
# image and no assembler is on the path: xraylist.py --core writes one out.
# The loader does not stand alone (it calls a resident X-RAY), so its image
# stays beside its listing, and its tape goes with X-RAY, whose AL reads it.
XRAYLIST    := python3 ../tools/xraylist.py
LISTINGS    := 703/listings

ray703-listings: $(RAY703_ROMS)/xray.bin $(LISTINGS)/loader.bin $(RAY703_ROMS)/loader.tape

$(RAY703_ROMS)/xray.bin: $(LISTINGS)/390779_XRAY_listing.txt ../tools/xraylist.py
	@mkdir -p $(RAY703_ROMS)
	$(XRAYLIST) $< --core $@

$(LISTINGS)/loader.bin: $(LISTINGS)/390682C_RelocatingLoader_listing.txt ../tools/xraylist.py
	$(XRAYLIST) $< --core $@

$(RAY703_ROMS)/loader.tape: $(LISTINGS)/390682C_RelocatingLoader_listing.txt ../tools/xraylist.py ../tools/asm703.py
	@mkdir -p $(RAY703_ROMS)
	$(XRAYLIST) $< --tape $@

# Re-assemble a transcript and diff it against the object code the 1968
# assembler printed, word for word. This is the check the listing cannot do for
# itself: the source text and the object column are independent readings of the
# same card, and asm703.py saw neither. The symbols, and every reference to
# them, are held to the cross reference at the listing's end as well.
ray703-verify:
	$(XRAYLIST) $(LISTINGS)/390682C_RelocatingLoader_listing.txt --verify
	$(XRAYLIST) $(LISTINGS)/390779_XRAY_listing.txt --verify
	$(XRAYLIST) $(LISTINGS)/393260_InitialLoader_listing.txt --verify
	$(XRAYLIST) $(LISTINGS)/390941E_SymbolicEditor_listing.txt --verify

# --- disc images ----------------------------------------------------------
# disks/ is gitignored like roms/, so the images a machine mounts are made
# here rather than checked in.

# A disc that boots: the boot sector in sector 0 of track 0, where the
# controller's LOAD button reads it. Derived from boot.bin, so it is rebuilt
# whenever that changes.
#
#   ./target/debug/emu -s ray703-load -r disks/ray703-boot.img
#
ray703-boot-disc: $(RAY703_DISKS)/ray703-boot.img

$(RAY703_DISKS)/ray703-boot.img: 703/boot.bin $(MKDISC703)
	@mkdir -p $(RAY703_DISKS)
	$(MKDISC703) $@ --boot $< --force

# A blank platter on unit 0, which is what the disc exerciser wants to write
# to. Never overwritten: once a guest has written to a disc it is data, so
# delete it by hand to start over.
ray703-blank-disc:
	@mkdir -p $(RAY703_DISKS)
	$(MKDISC703) $(RAY703_DISKS)/ray703-disc0.img

ray703-test: ray703-demo
	./run_ray703_demo_test.py

# Needs only python3: X-RAY and the relocating loader, from the listings,
# loading, linking and running a program off the teletype's tape reader.
ray703-xray-test: ray703-listings
	./run_ray703_xray_test.py

# Needs only python3: the initial loader, from its listing, loading a tape
# behind it off each of the two readers.
ray703-initload-test:
	./run_ray703_initload_test.py

# Raytheon's punch and reader test under that X-RAY, off the tape
# tools/fetch-roms.py puts in roms/703/diag.
ray703-punch-test:
	./run_ray703_punch_test.py

ray703-basic-test: ray703-basic
	./run_ray703_basic_test.sh

# Floating point BASIC held to the host's arithmetic, over the debug port.
ray703-fbasic-test: ray703-fbasic
	./run_ray703_fbasic_test.py

ray703-disc-test: ray703-disc
	./run_ray703_disc_test.sh

ray703-boot-test: ray703-boot
	./run_ray703_boot_test.sh

# The disassembler, against the listings' own mnemonics and asm703.py. The
# harness makes its core images from the transcripts itself.
ray703-dis-test:
	./run_ray703_dis_test.py

# The assembler's literals, macros, warnings, entries, libraries and
# segments, on decks the test writes itself.
ray703-asm-test:
	./run_ray703_asm_test.py

# Raytheon's 1970 diagnostics, off the paper tapes tools/fetch-roms.py puts
# in roms/703/diag.
ray703-diag-test:
	./run_ray703_diag_test.py

# Raytheon's math library, off its tape in roms/703/tapes, against the
# host's arithmetic.
ray703-math-test:
	./run_ray703_math_test.py

# The Symbolic Program Editor, the tape's and the listing's, on its own
# document's example.
ray703-edit-test:
	./run_ray703_edit_test.py

# Conversational FORTRAN under the Paper Tape I/O System, the tapes through
# the reader and the punch.
ray703-fortran-test:
	./run_ray703_fortran_test.py

# SYM I assembles PTIOS's source off the reader, and what it punches has to
# be PTIOS's binary tape.
ray703-sym-test: ray703-listings
	./run_ray703_sym_test.py

# The decks in 703/disasm: write them again from their tapes, runs and
# notes, and hold them to the tapes.
ray703-disasm:
	./703/disasm/decks.py

ray703-disasm-test:
	./run_ray703_disasm_test.py
