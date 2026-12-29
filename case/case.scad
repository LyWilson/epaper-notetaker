// Case for the recorder: Waveshare ESP32-S3-ePaper-1.54 V2 without touch. Same outside size as the stock case.
// Sizes in mm, from Waveshare's 3D model. Seen from the back: x from the button edge, y up from the USB end,
// z = 0 is the back of the board and the screen looks towards -z.
//   part = "test"   thin ring: print this first and check screws, buttons, USB, card and microphone hole
//   part = "front"  part = "back"   the case (4 screws M2 x 10 for plastic)
//   part = "check"  must be empty: whatever is left is where the case would hit the board or battery
part = "all"; // [all, test, front, back, check]

battery = [25, 35, 5];      // width, length, thickness of YOUR battery; its cable end towards the USB port
slack = 0.2;                // more if your printer makes tight holes

/* [Hidden] */
$fn = 48;
lo = [-2.9, -5.8, -6.2];    // outside corners
hi = [36.9, 47.2, 10.6];
wall = 1.6;
front = 1.5;
lid = 1.4;
rim = hi.z - lid;           // the back plate lies on the walls here
holes = [[3, -2.3], [31, -2.3], [3, 41.7], [31, 41.7]];
seat = 5.5;                 // under the screw heads
pwr = 5.5;                  // where the buttons are
boot = 16;
button_z = 1.4;
// Between the back plate's posts, beside the pin header, above the parts on the board.
room = [[0, 25.9], [0.6, 38.8], [3.5, rim]];

function size(r) = [r[0][1] - r[0][0], r[1][1] - r[1][0], r[2][1] - r[2][0]];
free = size(room);
assert(battery.x + 0.5 <= free.x && battery.y + 0.5 <= free.y && battery.z + 0.5 <= free.z,
       str("this battery does not fit; the room is ", free, " and it needs 0.5 to spare"));

module box(a, b) { translate(a) cube(b - a); }
module outline(inset = 0, r = 4.5) {
    translate([lo.x + inset, lo.y + inset]) offset(r = r - inset) offset(delta = inset - r)
        square([hi.x - lo.x - 2 * inset, hi.y - lo.y - 2 * inset]);
}
module slab(z0, z1, inset = 0) { translate([0, 0, z0]) linear_extrude(z1 - z0) outline(inset); }

// A springy tongue in the wall, held at its lower end, with a nub in front of the switch.
module button_cut(y) {
    top = y + 2.2;
    root = y - 6.2;
    for (z = [button_z - 3.1, button_z + 2.5]) box([lo.x - 1, root, z], [lo.x + wall + 1, top + 0.6, z + 0.6]);
    box([lo.x - 1, top, button_z - 3.1], [lo.x + wall + 1, top + 0.6, button_z + 3.1]);
    box([lo.x + 0.8, root, button_z - 3.1], [lo.x + wall + 1, top + 0.6, button_z + 3.1]);
}
// The nub leans at 45 degrees underneath, so that it prints without support.
module nub(y) {
    hull() {
        box([lo.x + 0.7, y - 1, button_z - 2.1], [lo.x + 0.8, y + 1, button_z + 1]);
        box([lo.x + 0.7, y - 1, button_z - 1], [-0.8, y + 1, button_z + 1]);
    }
}
// Holds the loose end of the tongue while it prints. Cut it with a knife afterwards.
module peg(y) { box([lo.x, y + 1.6, button_z - 3.2], [lo.x + 0.6, y + 2.2, button_z - 2.4]); }

module front() {
    difference() {
        union() {
            difference() { slab(lo.z, rim); slab(lo.z + front, rim + 1, wall); }
            // Posts under the four corners of the board, joined to the walls.
            intersection() {
                slab(lo.z, -1, 0.5);
                for (h = holes) {
                    low = h.y < 0;
                    left = h.x < 10;
                    box([left ? lo.x : 28, low ? lo.y : 38.6, lo.z + 0.1], [left ? 6 : hi.x, low ? -0.9 : hi.y, -1]);
                }
            }
        }
        for (h = holes) translate([h.x, h.y, -5.2]) cylinder(d = 1.7, h = 10);
        // Screen window, wider towards the outside.
        hull() {
            box([3.1, 8.5, lo.z + front], [30.9, 36.3, lo.z + front + 0.1]);
            box([1.9, 7.3, lo.z - 0.1], [32.1, 37.5, lo.z]);
        }
        // USB plug, card with room for a finger, microphone.
        translate([17, lo.y - 1, 0]) rotate([-90, 0, 0]) hull() for (x = [-3, 3]) translate([x, 0, 0]) cylinder(d = 7.2, h = wall + 2);
        box([lo.x - 1, 22.4, -0.5], [lo.x + wall + 1, 35.4, 2.2]);
        translate([lo.x - 3.2, 28.9, 0.8]) scale([1, 2, 1.6]) sphere(r = 4);
        translate([26.3, lo.y - 1, 0.8]) rotate([-90, 0, 0]) cylinder(d1 = 3.6, d2 = 1.8, h = wall + 1.1);
        for (y = [pwr, boot]) button_cut(y);
    }
    for (y = [pwr, boot]) { nub(y); peg(y); }
    // A dot to find the record button by touch.
    translate([lo.x + 0.1, boot, button_z]) scale([0.5, 1, 1]) sphere(r = 1.2);
}

module back() {
    difference() {
        union() {
            slab(rim, hi.z);
            difference() { slab(rim - 1.5, rim, wall + slack); slab(rim - 2, rim, wall + slack + 1.2); }
            intersection() {
                slab(0.05, rim, wall + slack);
                for (h = holes) translate([h.x, h.y, 0]) cylinder(d = 5.4, h = rim);
            }
            // Four corners that keep the battery in place.
            c = [room[0][0] + free.x / 2, room[1][0] + free.y / 2];
            difference() {
                box([c.x - battery.x / 2 - 0.25 - (free.x - battery.x) / 2 + 0.25, c.y - battery.y / 2 - 1.3, rim - 3],
                    [c.x + battery.x / 2 + 0.25 + (free.x - battery.x) / 2 - 0.25, c.y + battery.y / 2 + 1.3, rim]);
                box([c.x - battery.x / 2 - 0.3, c.y - battery.y / 2 - 0.3, 0], [c.x + battery.x / 2 + 0.3, c.y + battery.y / 2 + 0.3, rim]);
                box([lo.x, c.y - battery.y / 2 + 5, 0], [hi.x, c.y + battery.y / 2 - 5, rim]);
                box([c.x - battery.x / 2 + 5, lo.y, 0], [c.x + battery.x / 2 - 5, hi.y, rim]);
            }
        }
        for (h = holes) translate([h.x, h.y, 0]) {
            // The 0.2 left between them carries the ledge while printing; the screw goes through it.
            translate([0, 0, -1]) cylinder(d = 2.3, h = seat + 0.8);  // ends 0.2 before the seat
            translate([0, 0, seat]) cylinder(d = 4, h = 20);
        }
    }
}

// The board's parts as boxes, a little larger than in Waveshare's model.
module board() {
    e = 0.05;
    difference() {
        translate([1.5, -2.5, -1 + e]) linear_extrude(1 - e) offset(r = 1.5) square([31, 44.8]);
        for (h = holes) translate([h.x, h.y, -2]) cylinder(d = 2.1, h = 4);
    }
    for (p = [
        [[1.1, -0.52, -4.5], [32.9, 38.1, -1]],        // screen
        [[11.2, -4, -1.62], [22.8, 3.2, 1.6]],         // USB
        [[0.18, 20.6, -0.6], [15.2, 36.7, 1.85]],      // card
        [[-0.55, 3.2, -0.5], [3.45, 7.8, 3.3]],        // PWR
        [[-0.55, 13.7, -0.5], [3.45, 18.3, 3.3]],      // BOOT
        [[25, -3.7, 0], [27.6, -0.3, 1]],              // microphone
        [[30, 0.7, 0], [34, 8.3, 5.5]],                // battery plug
        [[30, 27.6, 0], [34, 35.2, 5.5]],              // speaker plug
        [[26.35, 10.5, 0], [33.45, 26.25, 9]],         // pin header
        [[26.6, 36.6, 0], [32.9, 38.6, 1]],            // antenna
        [[17.4, 30.9, 0], [21.5, 35.3, 2.8]],          // coil
    ]) box(p[0], p[1]);
}
module battery_block() {
    translate([room[0][0] + (free.x - battery.x) / 2, room[1][0] + (free.y - battery.y) / 2, rim - battery.z - 0.05]) cube(battery);
}

if (part == "front") front();
if (part == "back") translate([0, 0, hi.z]) rotate([180, 0, 0]) back();
if (part == "test") intersection() { front(); translate([-50, -50, -3]) cube([150, 150, 8]); }
if (part == "check") {
    intersection() { union() { front(); back(); } union() { board(); battery_block(); } }
    intersection() { front(); translate([0, 0, 0.02]) back(); }
    // The board must slide in from the back.
    intersection() { front(); translate([0, 0, -0.9]) linear_extrude(20) projection() board(); }
    intersection() { board(); battery_block(); }
}
if (part == "all") {
    front();
    translate([50, 0, 0]) back();
    %board();
}
