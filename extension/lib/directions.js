// SPDX-License-Identifier: GPL-2.0-or-later

// The geometry of an action wheel, as Gestos's own window works it out too: eight slots, clockwise
// from up, around a center where nothing is picked.

// How far from the center the pointer has to move before a slot is picked.
export const DEAD_ZONE = 28;

/**
 * The slot the pointer picks at this distance from the center: none near the center, and
 * otherwise the direction it's closest to, 0 being up and 2 right.
 *
 * @param {number} dx - across, right being more
 * @param {number} dy - down, as on the screen
 * @param {number} deadZone - how far from the center nothing is picked
 * @returns {number} the slot, or -1
 */
export function slotAt(dx, dy, deadZone = DEAD_ZONE) {
    if (Math.hypot(dx, dy) < deadZone)
        return -1;
    const degrees = (Math.atan2(dx, -dy) * 180 / Math.PI + 360) % 360;
    return Math.round(degrees / 45) % 8;
}

/**
 * Where a slot's middle is from the center, up being negative.
 *
 * @param {number} slot - 0 to 7, clockwise from up
 * @param {number} distance - from the center
 * @returns {number[]} x and y
 */
export function slotOffset(slot, distance) {
    const angle = slot * Math.PI / 4;
    return [distance * Math.sin(angle), -distance * Math.cos(angle)];
}

/**
 * Where the wheel's center goes so that all of it shows: at the pointer, moved in from the edges
 * of its monitor where it would be cut off.
 *
 * @param {number} pointer - where the pointer is, along one side
 * @param {number} radius - how far the wheel reaches from its center
 * @param {number} start - where the monitor starts, along the same side
 * @param {number} size - how long the monitor is along it
 * @returns {number} where the center goes
 */
export function centerOnMonitor(pointer, radius, start, size) {
    if (size <= 2 * radius)
        return start + size / 2;
    return Math.max(start + radius, Math.min(pointer, start + size - radius));
}
