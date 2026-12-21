// vim: ts=4:sw=4:expandtab:
// Copyright (c) 2026 Travis Geiselbrecht; MIT, see LICENSE.
//
// What the pages share: fetching the module and the software, booting a
// machine in a fresh instance, running it a sixtieth of a second at a
// time, the panel's pixels and clicks, and the terminals -- a teletype's
// paper or a VT100's screen, one on show, with tabs when the machine has
// more than one, keys and the wheel going to the one shown -- and the
// console, a line of the emulator's own commands and what they answer.
// The interface is web/src/lib.rs's module doc.

const FRAME_MS = 1000 / 60;
// a hidden tab or a stall runs no faster than this to catch up
const MAX_FRAMES_PER_TICK = 6;
// a mouse wheel's notch in pixels: a trackpad's run of small deltas adds
// up to notches, three lines of paper each
const NOTCH_PX = 40;
// the console's log keeps this many lines
const LOG_LINES = 400;

export async function fetchBytes(name) {
    const r = await fetch(name);
    if (!r.ok) throw new Error(`${name}: ${r.status} ${r.statusText}`);
    return new Uint8Array(await r.arrayBuffer());
}

// A key as the Model 33 sends it, after the SDL window's mapping
// (tty_keyboard_code and control_code in src/console): capitals only,
// Return is CR and shift-Return the LINE FEED key, both erase keys RUBOUT.
export function teletypeCode(ev) {
    if (ev.metaKey || ev.altKey) return null;
    const k = ev.key;
    if (ev.ctrlKey) {
        if (k === ' ' || k === '@') return 0x00;
        if (k.length !== 1) return null;
        const c = k.toUpperCase().charCodeAt(0);
        return c >= 0x40 && c <= 0x5f ? c & 0x1f : null;
    }
    if (k === 'Enter') return ev.shiftKey ? 0x0a : 0x0d;
    if (k === 'Backspace' || k === 'Delete') return 0x7f;
    if (k === 'Escape') return 0x1b;
    if (k.length === 1) {
        const c = k.toUpperCase().charCodeAt(0);
        if (c >= 0x20 && c < 0x7f) return c;
    }
    return null;
}

// terminal_kind's answers
const TELETYPE = 1, VT100 = 2;

// A key as the VT100 sends it, after the SDL window's mapping
// (vt100_keyboard_code and control_code in src/console): `{ key }` a byte,
// `{ bytes }` several, `{ special }` one whose code is the terminal's to
// choose (lib.rs's vt100_key). Characters as typed; Return is RETURN and
// shift-Return LINE FEED; both erase keys are DELETE, which sends DEL.
const VT100_SPECIAL = { ArrowUp: 1, ArrowDown: 2, ArrowRight: 3, ArrowLeft: 4 };
const PF = { F1: 'P', F2: 'Q', F3: 'R', F4: 'S' };
export function vt100Code(ev) {
    if (ev.metaKey || ev.altKey) return null;
    const k = ev.key;
    if (ev.ctrlKey) {
        const c = teletypeCode(ev);
        return c === null ? null : { key: c };
    }
    if (k === 'Enter') return ev.shiftKey ? { key: 0x0a } : { special: 5 };
    if (k in VT100_SPECIAL) return { special: VT100_SPECIAL[k] };
    if (k in PF) return { bytes: [0x1b, 0x4f, PF[k].charCodeAt(0)] };
    if (k === 'Backspace' || k === 'Delete') return { key: 0x7f };
    if (k === 'Escape') return { key: 0x1b };
    if (k === 'Tab') return { key: 0x09 };
    if (k.length === 1) {
        const c = k.charCodeAt(0);
        if (c >= 0x20 && c < 0x7f) return { key: c };
    }
    return null;
}

// A page's machine: the panel canvas, the terminal canvas and the tabs
// over it, the status line, and the console's form, input and log if the
// page has one. `halted` is what the status line says while the panel's
// run lamp is lit.
export class Machine {
    constructor({ panel, paper, tabs, status, halted, console }) {
        this.console = console ?? null;
        this.typed = [];    // the console's earlier lines
        this.recalled = 0;
        this.panelCanvas = panel;
        this.paperCanvas = paper;
        this.panelCtx = panel.getContext('2d');
        this.paperCtx = paper.getContext('2d');
        this.tabs = tabs;
        this.status = status;
        this.haltedMsg = halted;
        this.wasm = null;   // the compiled module, one for every power-on
        this.e = null;      // the running machine's exports
        this.slice = 0;     // machine cycles in a frame
        this.last = null;
        this.owed = 0;
        this.shown = 0;     // the terminal on show
        this.kind = TELETYPE;
        this.wheelPx = 0;
        this.listen();
        requestAnimationFrame(t => this.tick(t));
    }

    // The status line is a live region: write it only when it changes.
    setStatus(msg) {
        if (this.status.textContent !== msg) this.status.textContent = msg;
    }

    // A fresh instance is a fresh machine: `image`'s bytes staged, then
    // `boot(exports)`, which says whether it took them. `names` are the
    // terminals' tab labels, the console's first; one name is no tabs.
    async powerOn(image, boot, names) {
        // the old machine stops now, so nothing writes over what this says
        this.e = null;
        this.last = null;
        this.setStatus('Loading...');
        // compiled from bytes, so a server that doesn't know
        // application/wasm still serves it
        this.wasm ??= await WebAssembly.compile(await fetchBytes('emu.wasm'));
        const x = (await WebAssembly.instantiate(this.wasm, {})).exports;
        const p = x.staging(image.length) >>> 0;
        new Uint8Array(x.memory.buffer, p, image.length).set(image);
        if (!boot(x)) throw new Error('the machine did not take its software');
        this.panelCanvas.width = x.panel_width();
        this.panelCanvas.height = x.panel_height();
        this.slice = Math.round(x.clock_hz() / 60);
        this.e = x;
        this.makeTabs(names.slice(0, x.terminals()));
        this.select(0);
        // the first animation frame owes no time; draw the panel on it anyway
        this.owed = FRAME_MS;
    }

    put(ctx, ptr, w, h) {
        // a view straight onto the module's memory, used before the next call
        ctx.putImageData(new ImageData(new Uint8ClampedArray(this.e.memory.buffer, ptr >>> 0, w * h * 4), w, h), 0, 0);
    }

    tick(now) {
        requestAnimationFrame(t => this.tick(t));
        const e = this.e;
        if (!e) return;
        this.owed += Math.min(now - (this.last ?? now), MAX_FRAMES_PER_TICK * FRAME_MS);
        this.last = now;
        let panel = 0;
        // one panel render per machine frame: the lamps' filters are tuned
        // for sixty a second, whatever the display's rate
        for (; this.owed >= FRAME_MS; this.owed -= FRAME_MS) {
            e.run(this.slice);
            panel = e.panel_render();
        }
        if (panel) this.put(this.panelCtx, panel, this.panelCanvas.width, this.panelCanvas.height);
        this.drawTerminal(false);
        this.buttons.forEach((b, n) => {
            if (n !== this.shown) b.classList.toggle('unseen', e.paper_unseen(n) === 1);
        });
        this.setStatus(e.halted() ? this.haltedMsg : '');
    }

    drawTerminal(force) {
        const f = force ? 1 : 0;
        const ptr = this.kind === VT100
            ? this.e.screen_render(this.shown, performance.now(), f)
            : this.e.paper_render(this.shown, f);
        if (ptr) this.put(this.paperCtx, ptr, this.paperCanvas.width, this.paperCanvas.height);
    }

    // -- the console ----------------------------------------------------------

    // One of the emulator's command lines (lib.rs's `command`), done on the
    // machine as it stands; the reply's lines.
    command(line) {
        const e = this.e;
        const text = new TextEncoder().encode(line);
        new Uint8Array(e.memory.buffer, e.staging(text.length) >>> 0, text.length).set(text);
        const n = e.command();
        const reply = new TextDecoder().decode(new Uint8Array(e.memory.buffer, e.command_ptr() >>> 0, n));
        return reply.split('\n').filter(l => l !== '');
    }

    // A reply as a person reads it: a listing's lines, the answer, the
    // refusal.
    log(lines) {
        const log = this.console.log;
        const kept = (log.textContent + lines.join('\n') + '\n').split('\n');
        log.textContent = kept.slice(-LOG_LINES - 1).join('\n');
        log.scrollTop = log.scrollHeight;
    }

    listenConsole() {
        const { form, line } = this.console;
        form.addEventListener('submit', ev => {
            ev.preventDefault();
            const text = line.value.trim();
            if (text === '') return;
            line.value = '';
            if (this.typed[this.typed.length - 1] !== text) this.typed.push(text);
            this.recalled = 0;
            if (!this.e) {
                this.log([`emu> ${text}`, '? no machine is powered on']);
                return;
            }
            const said = this.command(text).flatMap(l =>
                l === 'ok' ? [] : [l.startsWith('err ') ? `? ${l.slice(4)}` : l.replace(/^(# |ok )/, '')]);
            this.log([`emu> ${text}`, ...said]);
        });
        // up and down bring earlier lines back
        line.addEventListener('keydown', ev => {
            if (ev.key !== 'ArrowUp' && ev.key !== 'ArrowDown') return;
            const n = this.recalled + (ev.key === 'ArrowUp' ? 1 : -1);
            if (n < 0 || n > this.typed.length) return;
            this.recalled = n;
            line.value = n === 0 ? '' : this.typed[this.typed.length - n];
            ev.preventDefault();
        });
    }

    // -- the terminals' tabs ------------------------------------------------

    makeTabs(names) {
        this.tabs.replaceChildren();
        this.tabs.hidden = names.length < 2;
        this.buttons = names.map((name, n) => {
            const b = document.createElement('button');
            b.type = 'button';
            b.role = 'tab';
            b.textContent = name;
            b.addEventListener('click', () => {
                this.select(n);
                this.paperCanvas.focus();
            });
            this.tabs.append(b);
            return b;
        });
    }

    select(n) {
        this.shown = n;
        this.wheelPx = 0;
        if (this.e) {
            const e = this.e;
            this.kind = e.terminal_kind(n);
            const vt = this.kind === VT100;
            this.paperCanvas.width = vt ? e.screen_width() : e.paper_width();
            this.paperCanvas.height = vt ? e.screen_height() : e.paper_height();
        }
        this.buttons.forEach((b, i) => {
            b.setAttribute('aria-selected', i === n ? 'true' : 'false');
            if (i === n) b.classList.remove('unseen');
        });
        const face = this.kind === VT100 ? 'screen' : 'paper';
        this.paperCanvas.setAttribute('aria-label', `${this.buttons[n]?.textContent ?? 'The console'}'s ${face}`);
        if (this.e) this.drawTerminal(true);
    }

    // -- input --------------------------------------------------------------

    panelPoint(ev) {
        const c = this.panelCanvas, r = c.getBoundingClientRect();
        return [
            Math.floor((ev.clientX - r.left) * c.width / r.width),
            Math.floor((ev.clientY - r.top) * c.height / r.height),
        ];
    }

    listen() {
        const panel = this.panelCanvas, paper = this.paperCanvas;
        panel.addEventListener('mousedown', ev => {
            if (!this.e) return;
            const [x, y] = this.panelPoint(ev);
            this.e.panel_click(x, y, ev.button === 2 ? 1 : 0);
        });
        panel.addEventListener('contextmenu', ev => ev.preventDefault());

        paper.addEventListener('keydown', ev => {
            const e = this.e;
            if (!e) return;
            if (this.kind === VT100) {
                const k = vt100Code(ev);
                if (k === null) return;
                if (k.special) e.vt100_key(this.shown, k.special);
                else for (const b of k.bytes ?? [k.key]) e.key(this.shown, b);
            } else {
                const c = teletypeCode(ev);
                if (c === null) return;
                e.key(this.shown, c);
            }
            ev.preventDefault();
        });
        // The wheel rolls the platen a notch at a time, deltas added up into
        // notches, and wheel up is back into the scrollback. At either stop
        // the wheel is the page's again.
        paper.addEventListener('wheel', ev => {
            const e = this.e;
            if (!e || ev.deltaY === 0 || this.kind !== TELETYPE) return;
            if (!e.paper_can_roll(this.shown, ev.deltaY < 0 ? 1 : -1)) {
                this.wheelPx = 0;
                return;
            }
            ev.preventDefault();
            if (Math.sign(this.wheelPx) === -Math.sign(ev.deltaY)) this.wheelPx = 0;   // reversed
            const px = ev.deltaMode === 1 ? NOTCH_PX / 3 : ev.deltaMode === 2 ? NOTCH_PX * 8 : 1;
            this.wheelPx += ev.deltaY * px;
            const notches = Math.trunc(this.wheelPx / NOTCH_PX);
            if (notches) {
                e.paper_wheel(this.shown, -notches);
                this.wheelPx -= notches * NOTCH_PX;
            }
        }, { passive: false });
        paper.addEventListener('mousedown', () => paper.focus());
        if (this.console) this.listenConsole();
    }
}

// Run `powerOn` now and on the form's submit, its failures on the status
// line.
export function powerOnFrom(form, machine, powerOn) {
    const go = async () => {
        try {
            await powerOn();
        } catch (err) {
            machine.setStatus(String(err));
        }
    };
    form.addEventListener('submit', ev => {
        ev.preventDefault();
        go();
    });
    go();
}
