//! Written by tools/panel/pack.py from layout.json: do not edit. Positions are millimetres from the top left of the
//! front, sizes of images are pixels of the large set (the small one has half of them).
#![cfg_attr(rustfmt, rustfmt_skip)]

pub const FRONT: (f32, f32) = (482.6, 133.33);
pub const PANEL: (usize, usize) = (6240, 1724);
/// Cut out of a second picture of the panel: id, place on the panel (x, y, w, h), place in the atlas.
pub const PATCHES: &[(&str, [usize; 4], (usize, usize))] = &[
    ("power", [5484, 312, 238, 272], (0, 0)),
    ("kb_layer", [872, 696, 252, 254], (238, 0)),
    ("call_l", [1356, 136, 252, 252], (490, 0)),
    ("oct_l", [1618, 136, 252, 252], (742, 0)),
    ("oct_r", [1880, 136, 252, 252], (994, 0)),
    ("call_r", [2142, 136, 252, 252], (1246, 0)),
    ("step_load", [2420, 136, 252, 252], (1498, 0)),
    ("step_enable", [2616, 136, 252, 252], (1750, 0)),
    ("edit", [1284, 636, 252, 252], (0, 272)),
    ("store", [1284, 832, 252, 252], (252, 272)),
    ("tape_load", [1284, 1030, 252, 252], (504, 272)),
    ("tape_dump", [1284, 1226, 252, 252], (756, 272)),
    ("k1", [1688, 636, 252, 252], (1008, 272)),
    ("k2", [1884, 636, 252, 252], (1260, 272)),
    ("k3", [2082, 636, 252, 252], (1512, 272)),
    ("k4", [1688, 832, 252, 252], (1764, 272)),
    ("k5", [1884, 832, 252, 252], (0, 524)),
    ("k6", [2082, 832, 252, 252], (252, 524)),
    ("k7", [1688, 1030, 252, 252], (504, 524)),
    ("k8", [1884, 1030, 252, 252], (756, 524)),
    ("k9", [2082, 1030, 252, 252], (1008, 524)),
    ("fwd", [1688, 1226, 252, 252], (1260, 524)),
    ("k0", [1884, 1226, 252, 252], (1512, 524)),
    ("rev", [2082, 1226, 252, 252], (1764, 524)),
    ("reldef_l", [2388, 770, 252, 252], (0, 776)),
    ("reldef_r", [2388, 1064, 252, 252], (252, 776)),
    ("pbdef_l", [2714, 770, 252, 252], (504, 776)),
    ("pbdef_r", [2714, 1064, 252, 252], (756, 776)),
    ("hold_l", [3040, 770, 252, 252], (1008, 776)),
    ("hold_r", [3040, 1064, 252, 252], (1260, 776)),
    ("mute", [466, 166, 252, 252], (1512, 776)),
    ("kb_whole", [872, 170, 252, 252], (1764, 776)),
    ("kb_split", [872, 434, 252, 252], (0, 1028)),
    ("uni_l", [878, 966, 252, 252], (252, 1028)),
    ("uni_r", [878, 1228, 252, 252], (504, 1028)),
    ("arp_up", [2880, 138, 252, 252], (756, 1028)),
    ("arp_left", [2880, 368, 252, 252], (1008, 1028)),
    ("arp_down", [3208, 138, 252, 252], (1260, 1028)),
    ("arp_pause", [3208, 368, 252, 252], (1512, 1028)),
    ("arp_random", [3536, 138, 252, 252], (1764, 1028)),
    ("arp_right", [3536, 368, 252, 252], (0, 1280)),
    ("autotune", [4288, 306, 254, 252], (252, 1280)),
    ("a440", [4520, 306, 252, 252], (506, 1280)),
    ("name", [4322, 114, 928, 204], (758, 1280)),
    ("logo", [5298, 120, 352, 204], (1686, 1280)),
];
pub const PATCH_ATLAS: (usize, usize) = (2048, 1532);

/// A knob's picture: a square, its left and top edge from the axis in mm, the frames from -150 to +150 degrees.
pub const KNOB_PX: usize = 362;
pub const KNOB_EDGE: f32 = -9.0;
pub const KNOB_FRAMES: usize = 76;
pub const KNOB_COLUMNS: usize = 10;
pub const KNOB_ATLAS: (usize, usize) = (3620, 2896);

/// Light: squares side by side, centred on a digit (segments a to g, point) or on an LED. Full scale is LIGHT_MAX.
pub const LIGHT_PX: usize = 414;
pub const LIGHT_MAX: f32 = 1.5;
/// What it falls on: a display's window, the black and the light part of the panel.
pub const WINDOW: [u8; 3] = [45, 28, 29];
pub const DARK: [u8; 3] = [33, 34, 37];
pub const FIELD: [u8; 3] = [215, 217, 197];
/// An unlit LED on the light part, and its size in mm.
pub const FIELD_LED: [u8; 3] = [59, 35, 40];
pub const LED_RADIUS: f32 = 1.3;
/// From the middle of a display to the middles of its two digits.
pub const DIGITS: [f32; 2] = [-6.7, 6.0];

/// Centres: left, right, step.
pub const DISPLAYS: [(f32, f32); 3] = [(117.21, 39.61), (172.77, 39.61), (203.62, 39.61)];
pub const BUTTONS: &[(&str, f32, f32)] = &[
    ("call_l", 114.38, 20.03),
    ("oct_l", 134.65, 20.03),
    ("oct_r", 154.84, 20.03),
    ("call_r", 175.12, 20.03),
    ("step_load", 196.61, 20.03),
    ("step_enable", 211.78, 20.03),
    ("edit", 108.78, 58.64),
    ("store", 108.78, 73.88),
    ("tape_load", 108.78, 89.12),
    ("tape_dump", 108.78, 104.36),
    ("k1", 140.01, 58.64),
    ("k2", 155.25, 58.64),
    ("k3", 170.49, 58.64),
    ("k4", 140.01, 73.88),
    ("k5", 155.25, 73.88),
    ("k6", 170.49, 73.88),
    ("k7", 140.01, 89.12),
    ("k8", 155.25, 89.12),
    ("k9", 170.49, 89.12),
    ("fwd", 140.01, 104.36),
    ("k0", 155.25, 104.36),
    ("rev", 170.49, 104.36),
    ("reldef_l", 194.18, 69.02),
    ("reldef_r", 194.18, 91.79),
    ("pbdef_l", 219.40, 69.02),
    ("pbdef_r", 219.40, 91.79),
    ("hold_l", 244.62, 69.02),
    ("hold_r", 244.62, 91.79),
    ("mute", 45.60, 22.35),
    ("kb_whole", 77.00, 22.60),
    ("kb_split", 77.00, 43.00),
    ("kb_layer", 77.00, 63.40),
    ("uni_l", 77.40, 84.20),
    ("uni_r", 77.40, 104.40),
    ("arp_up", 232.20, 20.20),
    ("arp_left", 232.20, 38.00),
    ("arp_down", 257.55, 20.20),
    ("arp_pause", 257.55, 38.00),
    ("arp_random", 282.90, 20.20),
    ("arp_right", 282.90, 38.00),
    ("autotune", 341.20, 33.20),
    ("a440", 359.10, 33.20),
];
/// The last field: on the light trimmer section.
pub const LEDS: &[(&str, f32, f32, bool)] = &[
    ("edit", 120.98, 58.04, false),
    ("store", 120.98, 73.28, false),
    ("tape_load", 120.98, 88.52, false),
    ("tape_dump", 120.98, 103.76, false),
    ("up_l", 134.93, 33.43, false),
    ("up_r", 155.13, 33.43, false),
    ("normal_l", 134.93, 39.35, false),
    ("normal_r", 155.13, 39.35, false),
    ("down_l", 134.93, 46.09, false),
    ("down_r", 155.13, 46.09, false),
    ("reldef_l", 194.18, 59.57, true),
    ("reldef_r", 194.18, 102.72, true),
    ("pbdef_l", 219.40, 59.57, true),
    ("pbdef_r", 219.40, 102.72, true),
    ("hold_l", 244.62, 59.57, true),
    ("hold_r", 244.62, 102.72, true),
    ("mute", 57.70, 22.35, false),
    ("kb_whole", 89.70, 22.60, false),
    ("kb_split", 89.70, 43.00, false),
    ("kb_layer", 89.70, 63.40, false),
    ("uni_l", 90.00, 84.20, false),
    ("uni_r", 90.00, 104.40, false),
    ("arp_up", 244.70, 20.75, false),
    ("arp_left", 244.70, 38.60, false),
    ("arp_down", 270.00, 20.75, false),
    ("arp_pause", 270.00, 38.60, false),
    ("arp_random", 294.80, 20.75, false),
    ("arp_right", 294.80, 38.60, false),
    ("tempo", 310.20, 47.80, false),
    ("autotune", 340.90, 47.00, false),
    ("a440", 358.80, 47.00, false),
];
/// The last field: how far it turns, in degrees.
pub const KNOBS: &[(&str, f32, f32, f32)] = &[
    ("phones", 45.90, 48.40, 300.0),
    ("arp_speed", 310.20, 34.70, 240.0),
    ("master_tune", 380.90, 35.10, 300.0),
    ("master_volume", 406.30, 35.10, 300.0),
    ("pot12", 280.37, 66.50, 300.0),
    ("pot4", 280.37, 91.90, 300.0),
    ("pot15", 305.77, 66.50, 300.0),
    ("pot6", 305.77, 91.90, 300.0),
    ("pot13", 331.17, 66.50, 300.0),
    ("pot7", 331.17, 91.90, 300.0),
    ("pot10", 356.57, 66.50, 300.0),
    ("pot5", 356.57, 91.90, 300.0),
    ("pot9", 381.97, 66.50, 300.0),
    ("pot1", 381.97, 91.90, 300.0),
    ("pot8", 407.37, 66.50, 300.0),
    ("pot3", 407.37, 91.90, 300.0),
    ("pot11", 432.77, 66.50, 300.0),
    ("pot0", 432.77, 91.90, 300.0),
];
/// Centre and size.
pub const POWER: [f32; 4] = [432.60, 33.70, 15.6, 19.4];
