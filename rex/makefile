# vim: ts=4:sw=4:expandtab:
#
# REX, the 703 executive, and what runs under it. Everything here is
# assembled by tools/asm703.py out of this directory plus the Tiny BASIC
# interpreter it shares with the standalone guest in test/703; the products
# land in build/, which is gitignored. The emulator's own guests and tests
# stay under test/ and do not depend on anything here.

ASM703    := ../tools/asm703.py
# What the assembler warns of is a mistake here: the build stops on one.
ASM       := $(ASM703) --werror
RELOAD703 := ../tools/reload703.py
MKDISC703 := ../tools/mkdisc703.py
FS703     := ./fs703.py
G703      := ../test/703
BCORE     := $(G703)/bcore.asm
BUILD     := build

.PHONY: all modules reloc-check bootdisc test session asm-test edit-test clean

all: $(BUILD)/rex.bin $(BUILD)/boot.bin modules bootdisc

# REX itself, one deck: the kernel and the shell in pages 0 and 1, and
# the filesystem, the swapper, the name parser and the loader's record
# reader at the top of core.
KERNEL := rexmac.asm rex.asm rexload.asm rexrec.asm rexfs.asm rexswap.asm rexname.asm

$(BUILD)/rex.bin: $(KERNEL) $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(KERNEL) -o $@ -l $(BUILD)/rex.lst

# The kernel's vector, cells and node layout as EQUs, which is all a
# module knows of it: the names rex.asm's NTRY cards list, at the values
# the same deck gives them. A rule of its own, so that the file is made
# whenever it is missing or behind the kernel's sources, and a change to
# the kernel assembles every module again against the kernel it will run
# under.
API := $(BUILD)/rexapi.asm

$(API): $(KERNEL) $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(KERNEL) --exports $@

# The boot sector the disc controller's LOAD button reads: one sector, 47
# words, which tools/mkdisc703.py holds it to.
$(BUILD)/boot.bin: boot.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) boot.asm -o $@ -l $(BUILD)/boot.lst

# --- modules --------------------------------------------------------------
# What loads under REX: relocatable objects in the 1968 loader's record
# format, each a deck that begins with the kernel's rexapi.asm.
# The utilities, each a file in util/ behind rexlib.asm, a library: the
# assembler takes the routines a deck names and leaves the rest. And the test
# modules beside them.
UTILS := type copy del ren squish dump put dir asm edit
UTIL_OBJS := $(UTILS:%=$(BUILD)/%.obj)

modules: $(BUILD)/hello.obj $(BUILD)/basic.obj $(BUILD)/fbasic.obj $(UTIL_OBJS) \
         $(BUILD)/dskt.obj $(BUILD)/fst.obj $(BUILD)/plat.obj $(BUILD)/nap.obj $(BUILD)/hog.obj \
         $(BUILD)/blip.obj $(BUILD)/far.obj $(BUILD)/shell.obj

$(UTIL_OBJS): $(BUILD)/%.obj: util/%.asm $(API) rexmac.asm rexlib.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(API) rexmac.asm rexlib.asm $< --object $@ -l $(BUILD)/$*.lst

$(BUILD)/nap.obj: $(API) rexmac.asm rexlib.asm nap.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(API) rexmac.asm rexlib.asm nap.asm --object $@ -l $(BUILD)/nap.lst

$(BUILD)/blip.obj: $(API) rexmac.asm rexlib.asm blip.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(API) rexmac.asm rexlib.asm blip.asm --object $@ -l $(BUILD)/blip.lst

$(BUILD)/hog.obj: $(API) rexmac.asm rexlib.asm hog.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(API) rexmac.asm rexlib.asm hog.asm --object $@ -l $(BUILD)/hog.lst

# A module of two segments, which the loader gives a page each.
FAR := $(API) rexmac.asm rexlib.asm far.asm

$(BUILD)/far.obj: $(FAR) $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(FAR) --object $@ -l $(BUILD)/far.lst

# The shell, SHELL.RX: every terminal's, the console's included, which
# the kernel loads off unit 0 as it comes up.
SHELLMOD := $(API) rexmac.asm shell.asm

$(BUILD)/shell.obj: $(SHELLMOD) $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(SHELLMOD) --object $@ -l $(BUILD)/shell.lst

$(BUILD)/hello.obj: $(API) hello.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(API) hello.asm --object $@ -l $(BUILD)/hello.lst

# The disc exerciser the scripted session runs three of at once.
$(BUILD)/dskt.obj: $(API) dskt.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(API) dskt.asm --object $@ -l $(BUILD)/dskt.lst

# The file calls' exerciser. rexlib.asm has the printer, for a module
# that would rather not write it again.
$(BUILD)/fst.obj: $(API) rexmac.asm rexlib.asm fst.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(API) rexmac.asm rexlib.asm fst.asm --object $@ -l $(BUILD)/fst.lst

# The two platters' exerciser: a write on unit 1 across a look at unit 0.
$(BUILD)/plat.obj: $(API) rexmac.asm rexlib.asm plat.asm $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(API) rexmac.asm rexlib.asm plat.asm --object $@ -l $(BUILD)/plat.lst

# What a deck assembled under REX begins with -- the kernel's interface, the
# macros, the library -- less its comments, which ASM would read a character
# at a time.
SQUEEZED := $(BUILD)/api.as $(BUILD)/mac.as $(BUILD)/lib.as

$(BUILD)/api.as: $(API) squeeze.py
	./squeeze.py $< $@
$(BUILD)/mac.as: rexmac.asm squeeze.py
	@mkdir -p $(BUILD)
	./squeeze.py $< $@
$(BUILD)/lib.as: rexlib.asm squeeze.py
	@mkdir -p $(BUILD)
	./squeeze.py $< $@

# Tiny BASIC as a module: its workspace, the glue that pays the
# interpreter's wrapper debts with the executive's services, and the
# interpreter itself, which the standalone guest in test/703 shares.
BASICMOD := $(API) brex.asm brtask.asm $(BCORE)

$(BUILD)/basic.obj: $(BASICMOD) $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(BASICMOD) --object $@ -l $(BUILD)/basic.lst

# The same with floating point, whose arithmetic is a segment of its own.
FBASICMOD := $(API) rexmac.asm fbrex.asm $(G703)/mlib.asm $(G703)/fpbas.asm brtask.asm $(BCORE)

$(BUILD)/fbasic.obj: $(FBASICMOD) $(ASM703)
	@mkdir -p $(BUILD)
	$(ASM) $(FBASICMOD) --object $@ -l $(BUILD)/fbasic.lst

# The relocation check: assemble a module absolute at a base, place its
# object at that base with the reference loader, and every word must
# agree. Hello's bases are one in each half of a word page, so a loader
# that took the byte page from >>11 instead of >>10 would be caught on
# the second, below word X'4000' and above it, where a byte address has
# its top bit set; BASIC's are the page's first word and second. The
# floating BASIC has a base for each segment, the arithmetic's first.
# Far has a base for each of its segments: neighbouring pages, and the
# second segment below the first with the fence between them. The shell
# is placed at a page's first word and further in, below the fence and
# above it.
HELLO_BASES := 0x1080 0x1C40 0x4080 0x5C40
BASIC_BASES := 0x1000 0x1001
FBASIC_BASES := 0x1000,0x1800 0x2802,0x1043
FAR_BASES   := 0x1000,0x1800 0x4100,0x1040
SHELL_BASES := 0x1000 0x1022 0x4000 0x5022

reloc-check: $(BUILD)/hello.obj $(BUILD)/basic.obj $(BUILD)/fbasic.obj $(BUILD)/far.obj $(BUILD)/shell.obj
	@for base in $(HELLO_BASES); do \
	    $(ASM) --org $$base $(API) hello.asm -m $(BUILD)/hello-$$base.map || exit 1; \
	    $(RELOAD703) $(BUILD)/hello.obj --base $$base --check $(BUILD)/hello-$$base.map || exit 1; \
	done
	@for base in $(BASIC_BASES); do \
	    $(ASM) --org $$base $(BASICMOD) -m $(BUILD)/basic-$$base.map || exit 1; \
	    $(RELOAD703) $(BUILD)/basic.obj --base $$base --check $(BUILD)/basic-$$base.map || exit 1; \
	done
	@for base in $(FBASIC_BASES); do \
	    $(ASM) --org $$base $(FBASICMOD) -m $(BUILD)/fbasic-$$base.map || exit 1; \
	    $(RELOAD703) $(BUILD)/fbasic.obj --base $$base --check $(BUILD)/fbasic-$$base.map || exit 1; \
	done
	@for base in $(FAR_BASES); do \
	    $(ASM) --org $$base $(FAR) -m $(BUILD)/far-$$base.map || exit 1; \
	    $(RELOAD703) $(BUILD)/far.obj --base $$base --check $(BUILD)/far-$$base.map || exit 1; \
	done
	@for base in $(SHELL_BASES); do \
	    $(ASM) --org $$base $(SHELLMOD) -m $(BUILD)/shell-$$base.map || exit 1; \
	    $(RELOAD703) $(BUILD)/shell.obj --base $$base --check $(BUILD)/shell-$$base.map || exit 1; \
	done

# The swap file: room for a dozen tasks the size of BASIC.
SWAP_SECTORS := 1024

# A platter that is the whole system: the boot sector, the kernel as
# REX.SY, a swap file, the modules -- every one but the BASICs marked as
# loadable above word X'4000', which leaves the core below it to BASIC --
# and what ASM wants to build one with, hello.asm to try it on. From the
# repo root,
#     ./target/debug/emu -s ray703-load -r rex/build/rex.img --fast-io
# presses LOAD on it. A build product, made afresh each time: nothing
# written to it outlives the next build, and the build writes nothing
# outside rex/build.
bootdisc: $(BUILD)/rex.bin $(BUILD)/boot.bin modules $(SQUEEZED)
	$(MKDISC703) $(BUILD)/rex.img --force --boot $(BUILD)/boot.bin
	$(FS703) $(BUILD)/rex.img --sys $(BUILD)/rex.bin --swap $(SWAP_SECTORS) \
	    --add BASIC $(BUILD)/basic.obj --add FBASIC $(BUILD)/fbasic.obj --add-high SHELL $(BUILD)/shell.obj \
	    --add-high HELLO $(BUILD)/hello.obj \
	    $(foreach u,$(UTILS),--add-high $(u) $(BUILD)/$(u).obj) \
	    --add API.AS $(BUILD)/api.as --add MAC.AS $(BUILD)/mac.as --add LIB.AS $(BUILD)/lib.as \
	    --add HELLO.AS hello.asm

# The scripted session, on a platter it makes for itself in a scratch
# directory -- so it wants the kernel and the modules. EMU_BIN in the
# environment names another emulator binary; the default is the debug build.
session: $(BUILD)/rex.bin $(BUILD)/boot.bin modules
	./run_rex_test.py

# ASM's modules against asm703.py's, the assembler itself among them.
asm-test: $(BUILD)/rex.bin $(BUILD)/boot.bin modules $(SQUEEZED)
	./run_asm_test.py

# EDIT against a model of it, and with ASM.
edit-test: $(BUILD)/rex.bin $(BUILD)/boot.bin modules $(SQUEEZED)
	./run_edit_test.py

test: session asm-test edit-test

clean:
	rm -rf $(BUILD)
