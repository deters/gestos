// The path of a gesture, drawn over everything on screen while it's being drawn, and faded once
// it's done, unless the show-gesture-path setting is off. The daemon says when a gesture starts and
// ends; in between, the path follows the pointer itself, read once a frame, so its tip stays right
// under the pointer.

import Cairo from 'cairo';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {smoothPath} from './smooth.js';

const DAEMON_INTERFACE = 'io.github.deters.Gestos.Daemon';
const DAEMON_PATH = '/io/github/deters/Gestos/Daemon';

const LINE_WIDTH = 5;
const FADE_TIME = 300;
// Room around the path for the particles of fire and magic powder, which drift off it.
const PARTICLE_ROOM = 130;
// The most particles at once, so that a long gesture can't slow the shell down.
const MAX_PARTICLES = 1500;
const PARTICLE_STYLES = {
    // Rise from all along the path, going from yellow to red as they cool.
    fire: {perFrame: 8, along: true, life: [0.4, 0.9], speed: 35, rise: -150, gravity: 0, size: [3, 8]},
    // Scatter from the pointer and sink, glittering.
    powder: {perFrame: 3, life: [0.5, 1.0], speed: 60, rise: 0, gravity: 120, size: [1.2, 3]},
};

export class GestureTrail {
    constructor(settings) {
        this._settings = settings;
        this._points = [];
        // The path's curves, worked out once for each point added, not for each frame or line drawn.
        this._curves = null;
        this._particles = [];
        // When the gesture ended, while the particles of its path are still fading.
        this._endedAt = null;
        this._style = 'line';
        // Only as big as the path, so redrawing it each frame takes no time.
        this._area = new St.DrawingArea({reactive: false, visible: false});
        this._area.connect('repaint', area => this._draw(area));
        Main.layoutManager.uiGroup.add_child(this._area);
        // Runs once a frame while a gesture is drawn.
        this._frames = new Clutter.Timeline({actor: this._area, duration: 1000, repeat_count: -1});
        this._frames.connect('new-frame', () => this._frame());

        // Only when gestures start and end. The daemon also says each time the pointer moves, which
        // is too often to handle here, and the pointer is read once a frame instead.
        this._signalIds = ['GestureStarted', 'GestureEnded'].map(signal =>
            Gio.DBus.session.signal_subscribe(null, DAEMON_INTERFACE, signal, DAEMON_PATH, null,
                Gio.DBusSignalFlags.NONE,
                () => (signal === 'GestureStarted' ? this._start() : this._end())));
    }

    destroy() {
        for (const id of this._signalIds)
            Gio.DBus.session.signal_unsubscribe(id);
        this._frames.stop();
        this._area.destroy();
    }

    _start() {
        this._area.remove_all_transitions();
        // Gestures don't run while the screen is locked, so their path isn't drawn over it.
        if (!this._settings.get_boolean('show-gesture-path') || Main.sessionMode.isLocked) {
            this._area.hide();
            return;
        }
        Main.layoutManager.uiGroup.set_child_above_sibling(this._area, null);
        this._area.opacity = 255;
        this._style = this._settings.get_string('gesture-path-style');
        this._room = this._style in PARTICLE_STYLES ? PARTICLE_ROOM : LINE_WIDTH;
        this._particles = [];
        this._endedAt = null;
        this._lastFrame = GLib.get_monotonic_time();
        this._points = [];
        this._curves = null;
        this._bounds = null;
        this._add();
        this._area.show();
        this._frames.start();
    }

    _add() {
        const [x, y] = global.get_pointer();
        const last = this._points.at(-1);
        if (last && last[0] === x && last[1] === y)
            return;
        this._points.push([x, y]);
        this._curves = null;
        const b = this._bounds;
        // The area only moves and grows when the path goes past it, as a new size is a new canvas.
        if (!b || x < b.left || y < b.top || x > b.right || y > b.bottom) {
            this._bounds = b
                ? {left: Math.min(b.left, x), top: Math.min(b.top, y),
                    right: Math.max(b.right, x), bottom: Math.max(b.bottom, y)}
                : {left: x, top: y, right: x, bottom: y};
            // Room for the line's width, or the particles, around the path.
            const {left, top, right, bottom} = this._bounds;
            this._area.set_position(left - this._room, top - this._room);
            this._area.set_size(right - left + 2 * this._room, bottom - top + 2 * this._room);
        }
        this._area.queue_repaint();
    }

    // Once a frame while a gesture is drawn, and after it while its particles fade.
    _frame() {
        if (this._endedAt === null)
            this._add();
        const style = PARTICLE_STYLES[this._style];
        if (!style)
            return;
        const now = GLib.get_monotonic_time();
        const seconds = Math.min((now - this._lastFrame) / 1e6, 0.05);
        this._lastFrame = now;
        if (this._endedAt === null)
            this._emit(style);
        // In place, as up to a few thousand of them change each frame, and a new list each time
        // leaves the Shell more to collect.
        const particles = this._particles;
        let alive = 0;
        for (const p of particles) {
            p.age += seconds;
            if (p.age >= p.life)
                continue;
            p.vy += style.gravity * seconds;
            p.x += p.vx * seconds;
            p.y += p.vy * seconds;
            particles[alive++] = p;
        }
        particles.length = alive;
        if (this._endedAt !== null && !this._particles.length &&
            now - this._endedAt > FADE_TIME * 1000)
            this._finish();
        else
            this._area.queue_repaint();
    }

    // A point anywhere along the path, for the fire to rise from the whole line.
    _pointAlong() {
        const points = this._points;
        const i = Math.floor(Math.random() * (points.length - 1));
        const t = Math.random();
        return [points[i][0] + (points[i + 1][0] - points[i][0]) * t,
            points[i][1] + (points[i + 1][1] - points[i][1]) * t];
    }

    _emit(style) {
        if (!this._points.length)
            return;
        // The longer the path, the more it takes to cover it, up to 16 more than the tip alone.
        const count = style.along
            ? style.perFrame + Math.min(Math.floor(this._points.length / 6), 16)
            : style.perFrame;
        for (let i = 0; i < count && this._particles.length < MAX_PARTICLES; i++) {
            // The first of them always at the tip, so it burns where the pointer is.
            const at = style.along && i > 0 && this._points.length > 1
                ? this._pointAlong() : this._points.at(-1);
            const angle = Math.random() * 2 * Math.PI;
            const speed = Math.random() * style.speed;
            const between = ([low, high]) => low + Math.random() * (high - low);
            this._particles.push({
                x: at[0] + (Math.random() - 0.5) * 6,
                y: at[1] + (Math.random() - 0.5) * 6,
                vx: Math.cos(angle) * speed,
                vy: Math.sin(angle) * speed + style.rise * (0.5 + Math.random() / 2),
                age: 0,
                life: between(style.life),
                size: between(style.size),
                // Which of the powder's colors, and whether it glitters as a star.
                tint: Math.random(),
                star: Math.random() < 0.25,
            });
        }
    }

    _finish() {
        this._frames.stop();
        this._area.hide();
        this._points = [];
        this._curves = null;
        this._particles = [];
        this._endedAt = null;
    }

    _end() {
        if (!this._area.visible) {
            this._frames.stop();
            return;
        }
        // Where the pointer was let go, which may be after the last frame.
        this._add();
        if (this._style in PARTICLE_STYLES) {
            // The frames go on until the particles are gone.
            this._endedAt = GLib.get_monotonic_time();
            return;
        }
        this._frames.stop();
        this._area.ease({
            opacity: 0,
            duration: FADE_TIME,
            onComplete: () => {
                this._area.hide();
                this._points = [];
                this._curves = null;
            },
        });
    }

    _draw(area) {
        if (this._points.length < 2)
            return;
        const cr = area.get_context();
        const {left, top, right, bottom} = this._bounds;
        // The area starts the line's width, or the particles' room, before the path does.
        cr.translate(this._room - left, this._room - top);
        if (this._style === 'fire')
            this._drawFire(cr);
        else if (this._style === 'powder')
            this._drawPowder(cr);
        else
            this._drawLine(cr, left, top, right, bottom);
        cr.$dispose();
    }

    // How much of the path is left while it fades after the gesture, from 1 to 0.
    _remaining() {
        if (this._endedAt === null)
            return 1;
        return Math.max(0, 1 - (GLib.get_monotonic_time() - this._endedAt) / (FADE_TIME * 1000));
    }

    _tracePath(cr) {
        cr.setLineCap(Cairo.LineCap.ROUND);
        cr.setLineJoin(Cairo.LineJoin.ROUND);
        cr.moveTo(...this._points[0]);
        this._curves ??= smoothPath(this._points);
        for (const curve of this._curves)
            cr.curveTo(...curve);
    }

    _drawFire(cr) {
        const remaining = this._remaining();
        cr.setOperator(Cairo.Operator.ADD);
        // The glow, then the flame, then the hot core, each narrower and brighter.
        // The flame wavers, so the line never sits still.
        const waver = 1 + 0.25 * Math.sin(GLib.get_monotonic_time() / 45000);
        for (const [width, r, g, b, alpha] of [
            [LINE_WIDTH * 7 * waver, 0.8, 0.1, 0.0, 0.1],
            [LINE_WIDTH * 4.5 * waver, 0.95, 0.2, 0.0, 0.2],
            [LINE_WIDTH * 2.6 * waver, 1.0, 0.45, 0.0, 0.45],
            [LINE_WIDTH * 1.2, 1.0, 0.85, 0.35, 0.85],
        ]) {
            cr.setSourceRGBA(r, g, b, alpha * remaining);
            cr.setLineWidth(width);
            this._tracePath(cr);
            cr.stroke();
        }
        for (const p of this._particles) {
            const heat = 1 - p.age / p.life;
            const radius = p.size * (0.4 + 0.6 * heat);
            cr.setSourceRGBA(1, 0.2 + 0.5 * heat, 0.3 * heat * heat, 0.25 * heat);
            cr.arc(p.x, p.y, radius * 2, 0, 2 * Math.PI);
            cr.fill();
            cr.setSourceRGBA(1, 0.25 + 0.6 * heat, 0.35 * heat * heat, 0.9 * heat);
            cr.arc(p.x, p.y, radius, 0, 2 * Math.PI);
            cr.fill();
        }
    }

    _drawPowder(cr) {
        cr.setOperator(Cairo.Operator.ADD);
        for (const p of this._particles) {
            const left = 1 - p.age / p.life;
            // Gold, violet and pink, flickering as they sink.
            const [r, g, b] = p.tint < 0.5 ? [1, 0.85, 0.4] : p.tint < 0.8 ? [0.7, 0.5, 1] : [1, 0.6, 0.85];
            const flicker = 0.6 + 0.4 * Math.sin(p.age * 40 + p.tint * 20);
            cr.setSourceRGBA(r, g, b, left * flicker);
            if (p.star) {
                const reach = p.size * 2.2;
                cr.setLineWidth(1);
                cr.moveTo(p.x - reach, p.y);
                cr.lineTo(p.x + reach, p.y);
                cr.moveTo(p.x, p.y - reach);
                cr.lineTo(p.x, p.y + reach);
                cr.stroke();
            } else {
                cr.arc(p.x, p.y, p.size * (0.5 + 0.5 * left), 0, 2 * Math.PI);
                cr.fill();
            }
        }
    }

    _drawLine(cr, left, top, right, bottom) {
        // The same violet to pink as in Gestos's own drawings.
        const gradient = new Cairo.LinearGradient(left, top, right, bottom);
        gradient.addColorStopRGBA(0, 0.49, 0.27, 0.90, 0.9);
        gradient.addColorStopRGBA(1, 0.98, 0.72, 0.80, 0.9);
        cr.setSource(gradient);
        cr.setLineWidth(LINE_WIDTH);
        this._tracePath(cr);
        cr.stroke();
    }
}
