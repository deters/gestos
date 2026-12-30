// SPDX-License-Identifier: GPL-2.0-or-later

import {exit} from 'system';

import {DEAD_ZONE, EdgeCrossing, centerOnMonitor, slotAt, slotOffset} from '../lib/directions.js';

const results = [];

results.push(['up is the first slot', slotAt(0, -100), 0]);
results.push(['right is the third', slotAt(100, 0), 2]);
results.push(['down left is the sixth', slotAt(-100, 100), 5]);
results.push(['up left is the last', slotAt(-100, -100), 7]);
results.push(['just left of up is up', slotAt(-10, -100), 0]);
results.push(['the center picks nothing', slotAt(5, -5), -1]);
results.push(['each slot is where its direction is',
    [0, 1, 2, 3, 4, 5, 6, 7].map(slot => slotAt(...slotOffset(slot, 100))), [0, 1, 2, 3, 4, 5, 6, 7]]);
results.push(['the dead zone is the one Gestos uses', DEAD_ZONE, 28]);
results.push(['stays at the pointer away from the edges', centerOnMonitor(500, 100, 0, 1000), 500]);
results.push(['moves in from the left edge', centerOnMonitor(20, 100, 0, 1000), 100]);
results.push(['moves in from the right edge', centerOnMonitor(990, 100, 0, 1000), 900]);
results.push(['works on a second monitor', centerOnMonitor(1010, 100, 1000, 1000), 1100]);

const crossing = new EdgeCrossing(160);
results.push(['going out past the edge gives the slot, once',
    [[0, 0], [150, 0], [165, 0], [0, 165], [0, 0], [0, 165]].map(at => crossing.moved(...at)),
    [-1, -1, 2, -1, -1, 4]]);
const outside = new EdgeCrossing(160);
results.push(['a pointer that starts outside the middle runs nothing',
    [[-170, 0], [-60, 0], [-170, 0]].map(at => outside.moved(...at)), [-1, -1, -1]]);

let failures = 0;
for (const [name, actual, expected] of results) {
    if (JSON.stringify(actual) === JSON.stringify(expected))
        continue;
    failures++;
    print(`FAIL ${name}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
}
print(`${results.length - failures} of ${results.length} passed`);
exit(failures ? 1 : 0);
