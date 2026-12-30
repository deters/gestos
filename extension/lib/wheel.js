// SPDX-License-Identifier: GPL-2.0-or-later

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {DEAD_ZONE, EdgeCrossing, centerOnMonitor, slotAt, slotOffset} from './directions.js';

// The disc behind the slots, and the circle in the middle where nothing is picked.
const RING_RADIUS = 180;
const CENTER_RADIUS = 40;
// How far each slot's middle is from the center. The slots fit between the middle and the disc's
// edge without touching each other.
const SLOT_DISTANCE = 120;
const SLOT_WIDTH = 84;
const SLOT_HEIGHT = 58;
// With Swipe, the ring has an edge, in a part for each action, that lights up as the pointer goes
// past it. Those that open another wheel have a color of their own. The wheel stays for that long, so it's seen.
const EDGE_WIDTH = 6;
const EDGE_GAP = 0.03;
const LIT_MILLIS = 120;
// How far the wheel reaches from its center.
const REACH = RING_RADIUS + 8;

/*
 * An action wheel around the pointer: up to eight actions, one in each direction. Moving the
 * pointer toward one picks it, and a click runs it, or moving on past the ring's edge. A click in
 * the middle, Escape, or waiting too long closes it. It's drawn by the Shell, so no window opens or takes focus.
 */
export class ActionWheel {
    // The name is shown in the middle. Each of the eight slots is null, or has a label, an icon's
    // name and whether it opens another wheel. Without a click, going past the ring's edge runs
    // what's there. The wheel closes by itself after so many milliseconds. Done is called once,
    // with the slot picked, or -1.
    constructor(name, slots, swipe, closeAfter, done) {
        this._name = name;
        this._slots = slots;
        this._crossing = swipe ? new EdgeCrossing(RING_RADIUS) : null;
        this._closeAfter = closeAfter;
        this._done = done;
        this._picked = -1;
        this._lit = -1;
    }

    // A wheel that fails to open is taken down before the error goes back to Gestos, which then
    // shows it in its own window, so the two never show together.
    open() {
        try {
            this._show();
        } catch (error) {
            this._takeDown();
            throw error;
        }
    }

    _show() {
        const [px, py] = global.get_pointer();
        const monitor = Main.layoutManager.monitors.find(m =>
            px >= m.x && px < m.x + m.width && py >= m.y && py < m.y + m.height) ??
            Main.layoutManager.primaryMonitor;
        this._x = Math.round(centerOnMonitor(px, REACH, monitor.x, monitor.width));
        this._y = Math.round(centerOnMonitor(py, REACH, monitor.y, monitor.height));
        // Near an edge, the pointer goes to the middle with the wheel, so it starts on nothing.
        if (this._x !== px || this._y !== py)
            warpPointer(this._x, this._y);
        else
            this._crossing?.moved(0, 0);

        this._layer = new St.Widget({
            reactive: true,
            can_focus: true,
            x: 0,
            y: 0,
            width: global.stage.width,
            height: global.stage.height,
        });

        this._ring = new St.DrawingArea({
            width: 2 * REACH,
            height: 2 * REACH,
            x: this._x - REACH,
            y: this._y - REACH,
        });
        this._ring.connect('repaint', area => {
            const cr = area.get_context();
            this._drawRing(cr);
            cr.$dispose();
        });
        this._layer.add_child(this._ring);

        const name = new St.Label({
            text: this._name,
            style: 'color: white; font-size: 9pt; font-weight: bold; text-align: center;',
        });
        name.clutter_text.ellipsize = Pango.EllipsizeMode.END;
        this._layer.add_child(name);
        const [, nameWidth] = name.get_preferred_width(-1);
        const width = Math.min(nameWidth, 2 * CENTER_RADIUS - 8);
        name.set_width(width);
        const [, nameHeight] = name.get_preferred_height(width);
        name.set_position(Math.round(this._x - width / 2), Math.round(this._y - nameHeight / 2));

        this._slots.forEach((slot, i) => this._addSlot(slot, i));

        this._layer.connect('motion-event', (_actor, event) => {
            if (this._lit >= 0)
                return Clutter.EVENT_STOP;
            const [x, y] = event.get_coords();
            this._pick(slotAt(x - this._x, y - this._y, DEAD_ZONE));
            const out = this._crossing?.moved(x - this._x, y - this._y) ?? -1;
            if (out >= 0 && this._slots[out])
                this._runLit(out);
            return Clutter.EVENT_STOP;
        });
        // Any button runs what's picked, as the gesture button's click reaches here like any other.
        // Nothing picked closes it.
        this._layer.connect('button-press-event', (_actor, event) => {
            if (this._lit >= 0)
                return Clutter.EVENT_STOP;
            const [x, y] = event.get_coords();
            const slot = slotAt(x - this._x, y - this._y, DEAD_ZONE);
            this._finish(slot >= 0 && this._slots[slot] ? slot : -1);
            return Clutter.EVENT_STOP;
        });
        this._layer.connect('key-press-event', (_actor, event) => {
            if (event.get_key_symbol() === Clutter.KEY_Escape) {
                this._finish(-1);
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });

        Main.layoutManager.uiGroup.add_child(this._layer);
        this._grab = Main.pushModal(this._layer, {actionMode: Shell.ActionMode.POPUP});
        this._timeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, this._closeAfter, () => {
            this._timeoutId = 0;
            this._finish(-1);
            return GLib.SOURCE_REMOVE;
        });
    }

    // An empty slot shows as a faint dot in its place, as slots never move.
    _addSlot(slot, i) {
        const [dx, dy] = slotOffset(i, SLOT_DISTANCE);
        if (!slot) {
            const dot = new St.Widget({
                width: 10,
                height: 10,
                style: 'border-radius: 5px; background-color: rgba(255, 255, 255, 0.25);',
            });
            dot.set_position(Math.round(this._x + dx - 5), Math.round(this._y + dy - 5));
            this._layer.add_child(dot);
            return;
        }
        // In the middle of the slot, whether the label takes one line or two.
        const box = new St.BoxLayout({
            orientation: Clutter.Orientation.VERTICAL,
            width: SLOT_WIDTH,
            height: SLOT_HEIGHT,
            style: 'spacing: 3px; color: white;',
        });
        box.add_child(new St.Icon({
            icon_name: slot.icon || 'system-run-symbolic',
            icon_size: 20,
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.END,
            y_expand: true,
        }));
        const label = new St.Label({
            text: slot.opensWheel ? `${slot.label} ›` : slot.label,
            style: 'font-size: 9pt; text-align: center;',
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.START,
            y_expand: true,
        });
        label.clutter_text.line_wrap = true;
        label.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        label.clutter_text.ellipsize = Pango.EllipsizeMode.END;
        box.add_child(label);
        box.set_position(Math.round(this._x + dx - SLOT_WIDTH / 2), Math.round(this._y + dy - SLOT_HEIGHT / 2));
        this._layer.add_child(box);
    }

    _pick(slot) {
        if (slot >= 0 && !this._slots[slot])
            slot = -1;
        if (slot === this._picked)
            return;
        this._picked = slot;
        this._ring.queue_repaint();
    }

    // A dark disc, the picked direction's part of it lit, and a darker circle in the middle.
    _drawRing(cr) {
        const c = REACH;
        cr.setSourceRGBA(0.1, 0.1, 0.12, 0.8);
        cr.arc(c, c, RING_RADIUS, 0, 2 * Math.PI);
        cr.fill();
        if (this._picked >= 0) {
            // Cairo's angles start at the right and go clockwise; slots start at the top.
            const middle = this._picked * Math.PI / 4 - Math.PI / 2;
            cr.setSourceRGBA(0.21, 0.52, 0.89, 0.75);
            cr.arc(c, c, RING_RADIUS, middle - Math.PI / 8, middle + Math.PI / 8);
            cr.arcNegative(c, c, CENTER_RADIUS, middle + Math.PI / 8, middle - Math.PI / 8);
            cr.closePath();
            cr.fill();
        }
        if (this._crossing) {
            cr.setLineWidth(EDGE_WIDTH);
            this._slots.forEach((slot, i) => {
                if (!slot)
                    return;
                const middle = i * Math.PI / 4 - Math.PI / 2;
                if (i === this._lit)
                    cr.setSourceRGBA(1, 0.82, 0.25, 1);
                else if (slot.opensWheel)
                    cr.setSourceRGBA(0.24, 0.88, 0.76, 0.95);
                else
                    cr.setSourceRGBA(1, 1, 1, 0.75);
                cr.newPath();
                cr.arc(c, c, RING_RADIUS - EDGE_WIDTH / 2, middle - Math.PI / 8 + EDGE_GAP, middle + Math.PI / 8 - EDGE_GAP);
                cr.stroke();
            });
        }
        cr.setSourceRGBA(0.06, 0.06, 0.08, 1);
        cr.arc(c, c, CENTER_RADIUS, 0, 2 * Math.PI);
        cr.fill();
    }

    // Lights the edge the pointer went past, and runs its action a moment later, whatever comes
    // next. That takes the place of closing by itself.
    _runLit(slot) {
        this._lit = slot;
        this._ring.queue_repaint();
        if (this._timeoutId)
            GLib.source_remove(this._timeoutId);
        this._timeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, LIT_MILLIS, () => {
            this._timeoutId = 0;
            this._finish(slot);
            return GLib.SOURCE_REMOVE;
        });
    }

    // Closes it as cancelled, as when the extension is turned off.
    close() {
        this._finish(-1);
    }

    _finish(choice) {
        const done = this._done;
        this._takeDown();
        done?.(choice);
    }

    // Removes the wheel and lets go of the pointer and keyboard. After this, nothing is answered.
    _takeDown() {
        this._done = null;
        if (this._timeoutId) {
            GLib.source_remove(this._timeoutId);
            this._timeoutId = 0;
        }
        if (this._grab) {
            Main.popModal(this._grab);
            this._grab = null;
        }
        this._layer?.destroy();
        this._layer = null;
    }
}

// Moves the pointer. Where the Shell doesn't offer it, the pointer stays, and the wheel still
// works from where its middle is.
function warpPointer(x, y) {
    try {
        global.stage.context.get_backend().get_default_seat().warp_pointer(x, y);
    } catch (e) {
        console.debug(`Gestos: couldn't move the pointer to the wheel: ${e}`);
    }
}
