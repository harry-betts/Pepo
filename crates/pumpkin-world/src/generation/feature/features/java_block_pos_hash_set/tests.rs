//! Oracle test: the cases below are generated identically by a small Java program that drives a
//! real `java.util.HashSet` (`OpenJDK` 25) with a key class whose `hashCode`/`equals`/`compareTo`
//! match `BlockPos`/`Vec3i` and which, like `BlockPos`, does not itself implement `Comparable`.
//! Each expected row is `(case, len, table length, tree bins, equal-hash pair present, FNV hash)`;
//! the FNV hash covers every insert result, every `pop_first` (`iterator().next()` +
//! `Iterator.remove()`) result and the final iteration order.

use super::JavaBlockPosHashSet;
use pumpkin_util::math::position::BlockPos;

struct Gen {
    s: u64,
    h: u64,
    set: JavaBlockPosHashSet,
}

impl Gen {
    fn next(&mut self) -> i32 {
        self.s = self
            .s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.s >> 33) as i32
    }

    fn next_int(&mut self, b: i32) -> i32 {
        self.next() % b
    }

    fn mix(&mut self, v: i32) {
        self.h ^= u64::from(v as u32);
        self.h = self.h.wrapping_mul(0x0100_0000_01b3);
    }

    fn ins(&mut self, x: i32, y: i32, z: i32) {
        let r = self.set.insert(BlockPos::new(x, y, z));
        self.mix(if r { 3 } else { 4 });
    }

    fn pop(&mut self) {
        let p = self.set.pop_first().expect("non-empty");
        self.mix(1);
        self.mix(p.0.x);
        self.mix(p.0.y);
        self.mix(p.0.z);
    }

    fn column(&mut self, cx: i32, cy: i32, cz: i32, pops: bool) {
        let step = STEPS[self.next_int(6) as usize];
        let n = 9 + self.next_int(120);
        let axis = self.next_int(3);
        for k in 0..n {
            let d = k * step;
            match axis {
                0 => self.ins(cx + d, cy, cz),
                1 => self.ins(cx, cy + d, cz),
                _ => self.ins(cx, cy, cz + d),
            }
            if pops && !self.set.is_empty() && self.next_int(4) == 0 {
                self.pop();
            }
        }
    }
}

const STEPS: [i32; 6] = [16, 32, 64, 128, 256, 1024];
const FIXED: [[i32; 4]; 9] = [
    [1, 1515, -23, 1760],
    [0, 1515, -23, 1760],
    [1, -1515, -23, -1760],
    [0, -1515, 40, -1760],
    [3, 0, 64, 0],
    [0, -7, -60, -9],
    [4, 1515, -23, 1760],
    [5, -300, 12, 77],
    [2, 0, 0, 0],
];

fn run(i: u32) -> (usize, usize, usize, u64) {
    let mut g = Gen {
        s: u64::from(i)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(1),
        h: 0xcbf2_9ce4_8422_2325,
        set: JavaBlockPosHashSet::new(),
    };
    let mut cx = g.next_int(60000) - 30000;
    let mut cy = g.next_int(384) - 64;
    let mut cz = g.next_int(60000) - 30000;
    let mut kind = (i % 6) as i32;
    if i >= 1000 {
        let f = FIXED[(i - 1000) as usize];
        [kind, cx, cy, cz] = f;
    }
    match kind {
        0 => {
            let r = 1 + g.next_int(8);
            let layers = 1 + g.next_int(3);
            for dy in 0..layers {
                for dx in -r..=r {
                    for dz in -r..=r {
                        g.ins(cx + dx, cy + dy, cz + dz);
                    }
                }
            }
        }
        1 => {
            let r = 4 + g.next_int(4);
            let layers = 1 + g.next_int(2);
            for dy in 0..layers {
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx * dx + dz * dz <= r * r && g.next_int(5) != 0 {
                            g.ins(cx + dx, cy - dy, cz + dz);
                        }
                    }
                }
            }
        }
        2 => {
            let n = 1 + g.next_int(400);
            let w = 1 + g.next_int(31);
            for _ in 0..n {
                let (x, y, z) = (g.next_int(w), g.next_int(w), g.next_int(w));
                g.ins(cx + x, cy + y, cz + z);
            }
        }
        3 => {
            g.column(cx, cy, cz, false);
            let m = g.next_int(50);
            for _ in 0..m {
                let (x, y, z) = (g.next_int(31), g.next_int(31), g.next_int(31));
                g.ins(cx + x, cy + y, cz + z);
            }
        }
        4 => {
            let w = 5 + g.next_int(27);
            let n = 50 + g.next_int(400);
            for _ in 0..n {
                if !g.set.is_empty() && g.next_int(10) < 3 {
                    g.pop();
                } else {
                    let (x, y, z) = (g.next_int(w), g.next_int(w), g.next_int(w));
                    g.ins(cx + x, cy + y, cz + z);
                }
            }
        }
        _ => g.column(cx, cy, cz, true),
    }
    let order: Vec<BlockPos> = g.set.iter().copied().collect();
    assert_eq!(order.len(), g.set.len());
    for p in &order {
        assert!(g.set.contains(p));
        g.mix(2);
        g.mix(p.0.x);
        g.mix(p.0.y);
        g.mix(p.0.z);
    }
    let (table, trees) = g.set.shape();
    (g.set.len(), table, trees, g.h)
}

#[test]
fn java_block_pos_hash_set_matches_openjdk_oracle() {
    let mut checked = 0;
    let mut with_trees = 0;
    for &(i, len, table, trees, equal_hash, hash) in EXPECTED {
        if equal_hash && trees > 0 {
            // Equal hashCodes inside a tree bin: vanilla breaks ties by identityHashCode.
            continue;
        }
        assert_eq!(run(i), (len, table, trees, hash), "case {i}");
        checked += 1;
        with_trees += usize::from(trees > 0);
    }
    assert!(checked >= 300 && with_trees >= 50, "{checked} {with_trees}");
}

#[test]
fn java_block_pos_hash_set_pop_matches_iteration_order() {
    let mut set: JavaBlockPosHashSet = (0..200)
        .map(|k| BlockPos::new(k * 64, 5, -3))
        .chain((0..50).map(|k| BlockPos::new(k % 7, k / 7, 1)))
        .collect();
    let order: Vec<BlockPos> = set.iter().copied().collect();
    let mut popped = Vec::new();
    while let Some(p) = set.pop_first() {
        popped.push(p);
    }
    assert_eq!(order, popped);
    assert!(set.is_empty());
}

#[rustfmt::skip]
const EXPECTED: &[(u32, usize, usize, usize, bool, u64)] = &[
    (0, 225, 512, 0, false, 0xc0266e3627b94bc7),
    (1, 239, 512, 0, false, 0x2337d5f332824c81),
    (2, 94, 128, 0, false, 0xee55fd1a4148e1b3),
    (3, 109, 256, 0, false, 0xc4a43ca6c3abe104),
    (4, 103, 256, 0, false, 0xa66b96e96d053b50),
    (5, 28, 64, 2, false, 0x14bf7e1a3f7f59e7),
    (6, 75, 128, 0, false, 0x7e54030c9357f1fc),
    (7, 67, 128, 0, false, 0x486e0fa7e39ac9ef),
    (8, 210, 512, 0, false, 0x7db0123b0339139d),
    (9, 99, 256, 1, false, 0xbf731d94e768ee7f),
    (10, 27, 64, 0, false, 0x8c0153794141845a),
    (11, 47, 64, 4, false, 0x93020d11e483ccd6),
    (12, 242, 512, 0, false, 0x9c393faf69c5eaa0),
    (13, 39, 64, 0, false, 0x8fb045a0a9d7d6e1),
    (14, 334, 512, 0, false, 0xb37729d44419d052),
    (15, 138, 256, 2, false, 0xb050961501b409e6),
    (16, 168, 256, 0, false, 0x51bcc91024b4e452),
    (17, 52, 128, 6, false, 0xb7c3eb2c5ece009e),
    (18, 289, 512, 0, false, 0x407abeea80892a91),
    (19, 249, 512, 0, false, 0xd56ef02aa3744cc3),
    (20, 65, 128, 0, false, 0x2067cf79337555b0),
    (21, 130, 256, 0, false, 0x699f9f9c54392d94),
    (22, 112, 256, 0, false, 0x495ebd1f0608457e),
    (23, 65, 128, 0, false, 0x6a537f682ead2fc4),
    (24, 147, 256, 0, false, 0x2ada0e8003a3ea25),
    (25, 89, 128, 0, false, 0x45584b45a05dc67c),
    (26, 188, 256, 0, false, 0xde12441634467ae5),
    (27, 49, 128, 0, false, 0x31ab1147cd18ddd2),
    (28, 39, 64, 0, false, 0x28ec9962630d3192),
    (29, 80, 128, 2, false, 0x6e14e1c4162ff6ce),
    (30, 338, 512, 0, false, 0x2ae6ec088879e4cc),
    (31, 133, 256, 0, false, 0xb62f2914efdcaf96),
    (32, 309, 512, 0, false, 0xa1980425cfcfb7ac),
    (33, 38, 64, 0, false, 0xa0fdc378b24742fc),
    (34, 150, 256, 0, false, 0xc0974a5ad5c13038),
    (35, 89, 128, 7, false, 0xb8f705c684ac14da),
    (36, 289, 512, 0, false, 0x2d0410afc019d9e2),
    (37, 39, 64, 0, false, 0x8e14cc2d6c5dbe3e),
    (38, 1, 16, 0, false, 0x7333b792ce262c88),
    (39, 79, 128, 1, true, 0x61803ef8a7cfdac6),
    (40, 99, 256, 0, false, 0xa43444dd6ba4e312),
    (41, 14, 64, 1, false, 0x9d85c12980c95d22),
    (42, 49, 128, 0, false, 0x6f4f37f96245bf46),
    (43, 231, 512, 0, false, 0x27e682a133823c15),
    (44, 89, 128, 0, false, 0x88bf3ba78cb3609f),
    (45, 68, 128, 0, false, 0x1cc6df86f540667c),
    (46, 27, 64, 0, false, 0xa57a578dfc49c2e5),
    (47, 33, 64, 0, false, 0x757497ab748e9a92),
    (48, 507, 1024, 0, false, 0x110e2fe07dc8a872),
    (49, 94, 128, 0, false, 0x80278037e8a349bf),
    (50, 217, 512, 0, false, 0x9c6e81114f2b6ad7),
    (51, 107, 256, 0, false, 0x34a3b886eeb66196),
    (52, 138, 256, 0, false, 0x73a76e73d97d2c29),
    (53, 39, 64, 0, false, 0x035fa270d5462de2),
    (54, 18, 32, 0, false, 0xc9a0529927919486),
    (55, 132, 256, 0, false, 0x5cd910d1d02247fe),
    (56, 2, 16, 0, false, 0xb8589cec7725fd40),
    (57, 147, 256, 9, false, 0xf3cbecbf0c5c5a26),
    (58, 98, 256, 0, false, 0x61088969826c95a0),
    (59, 54, 128, 0, false, 0x4bb1558930895bbb),
    (60, 81, 128, 0, false, 0x11203b35f1fcb41b),
    (61, 36, 64, 0, false, 0xce308709b0222b62),
    (62, 120, 256, 0, false, 0x01b6d3de43d31bc1),
    (63, 138, 256, 1, false, 0x376308911c5a0a82),
    (64, 39, 64, 0, false, 0xc21f514f76397674),
    (65, 69, 128, 1, false, 0x52e8fc715ff49fd2),
    (66, 675, 1024, 0, false, 0x293649e213190926),
    (67, 181, 256, 0, false, 0x14bbf930e9776245),
    (68, 243, 512, 0, false, 0xdfbc1967a364d7a7),
    (69, 57, 128, 0, false, 0x1653243812b1c894),
    (70, 106, 256, 0, false, 0xf6f0404b37771a94),
    (71, 81, 128, 2, false, 0xdbf320c2848365b4),
    (72, 50, 128, 0, false, 0x3b983fd26f827d9a),
    (73, 136, 256, 0, false, 0x8f42f673ce9d5d0a),
    (74, 362, 512, 0, false, 0x11f620aef666edb0),
    (75, 47, 64, 0, false, 0xd43f0de34d9188bb),
    (76, 57, 128, 0, false, 0x6d603292e012b838),
    (77, 95, 128, 0, false, 0x44280c2909f12e8a),
    (78, 121, 256, 0, false, 0xfc4a0e8a216a91a5),
    (79, 33, 64, 0, false, 0x4fce65ccc9f96c3e),
    (80, 94, 128, 0, false, 0xd3f5a4bae2d2c896),
    (81, 88, 128, 3, false, 0x53be8ef1cd3c4eb6),
    (82, 178, 256, 0, false, 0xc7f9e0797db2f755),
    (83, 15, 64, 0, false, 0x57a1b3844bd12623),
    (84, 867, 2048, 0, false, 0xa4375d656fe21bb5),
    (85, 235, 512, 0, false, 0xf5e721bea5de0835),
    (86, 215, 512, 0, false, 0xcc1bad3dc6560a84),
    (87, 77, 128, 2, false, 0x9616c3b94effa771),
    (88, 134, 256, 0, false, 0x87332c7de696f8dd),
    (89, 32, 64, 1, false, 0x523b6ee89eb51f33),
    (90, 98, 256, 0, false, 0xc21cee08e88c1404),
    (91, 90, 128, 0, false, 0x6f7a00e5e957cced),
    (92, 338, 512, 0, false, 0x85c6b994adb92e89),
    (93, 116, 256, 8, false, 0x7b8bb3e5fce7d886),
    (94, 39, 64, 0, false, 0xde7cc546b7110b83),
    (95, 47, 64, 1, false, 0xe3ffcc982997ea17),
    (96, 121, 256, 0, false, 0x7780c5e46cd07228),
    (97, 132, 256, 0, false, 0xef8f374ae3aacd0f),
    (98, 1, 16, 0, false, 0x42fc099caad19293),
    (99, 108, 256, 0, false, 0xee8aebb4429bb9f7),
    (100, 181, 256, 0, false, 0xfee1de511911ce12),
    (101, 59, 128, 0, false, 0x1f8f02302e342622),
    (102, 867, 2048, 0, false, 0xa6ca511e6ca5a66b),
    (103, 44, 64, 0, false, 0x8c60e23ef228d9a7),
    (104, 92, 128, 0, false, 0x45fdfb5c1b35599a),
    (105, 146, 256, 0, false, 0x42f6f7e9fdc72f62),
    (106, 131, 256, 0, false, 0x6e3be3605161393c),
    (107, 64, 128, 4, false, 0x8b9ad581020f6547),
    (108, 147, 256, 0, false, 0xe93beaf76754d42b),
    (109, 238, 512, 0, false, 0x56049f34af534651),
    (110, 226, 512, 0, false, 0xd5e89bb319072c4d),
    (111, 16, 64, 0, false, 0xe2354deea0dfaca0),
    (112, 48, 64, 0, false, 0xdeed7b2a45a96882),
    (113, 75, 128, 3, false, 0x874422c49577aeb0),
    (114, 338, 512, 0, false, 0x99adbde0bb2f97a2),
    (115, 91, 128, 0, false, 0x9bf72a4f39df4779),
    (116, 31, 64, 0, false, 0x7e98cd474714c1da),
    (117, 55, 128, 1, false, 0xdccdcfc4f6c386b7),
    (118, 118, 256, 0, false, 0x48e3aa7c8afefaf7),
    (119, 94, 128, 6, false, 0x1f1806969397e90b),
    (120, 9, 16, 0, false, 0xf047cbfd83e64f65),
    (121, 80, 128, 0, false, 0x4979da4171c0e52a),
    (122, 151, 256, 0, false, 0xc7e86034efa03e90),
    (123, 96, 128, 0, false, 0x739c6f6eeb27b342),
    (124, 76, 128, 0, false, 0x6f23ea45578a3e8d),
    (125, 16, 32, 0, false, 0xab519216aae008e1),
    (126, 243, 512, 0, false, 0x096c9be0036ee7be),
    (127, 124, 256, 0, false, 0x633e78636d2c2087),
    (128, 272, 512, 0, false, 0x6498403c167599a1),
    (129, 85, 128, 0, false, 0x79813bf9f09e55fe),
    (130, 39, 64, 0, false, 0x7e02b33c6f4bfe87),
    (131, 24, 64, 0, false, 0xe9fd178ee2f2e95f),
    (132, 450, 1024, 0, false, 0xeeb15567115eabf2),
    (133, 183, 256, 0, false, 0x19cd3a4d126ea64b),
    (134, 399, 1024, 0, false, 0xf0911c4aa13491b1),
    (135, 126, 256, 0, false, 0x886c6e1437f25b8d),
    (136, 106, 256, 0, false, 0x81fc9e9577cff973),
    (137, 42, 64, 2, false, 0x73c5028b3d4c1007),
    (138, 25, 64, 0, false, 0x75253f17351cdf94),
    (139, 135, 256, 0, false, 0x8656248e88f4d413),
    (140, 123, 256, 0, false, 0xe3ab67f6c624aea7),
    (141, 117, 256, 1, false, 0xa59eb88673b34151),
    (142, 58, 128, 0, false, 0x80aa270bc12fab6e),
    (143, 50, 128, 4, false, 0x65018be64fab8d49),
    (144, 363, 512, 0, false, 0xfecbbcfedf7f9c64),
    (145, 37, 64, 0, false, 0xad5c01b6eb9dd8be),
    (146, 246, 512, 0, false, 0x9b8fa017e50787eb),
    (147, 156, 256, 0, false, 0x76aeb6616fdcb259),
    (148, 32, 64, 0, false, 0xcebdccf0acf33496),
    (149, 72, 128, 6, false, 0x134aec70998e585a),
    (150, 578, 1024, 0, false, 0xa87e61fa33a3f9fa),
    (151, 223, 512, 0, false, 0xc785d6080495aa99),
    (152, 364, 512, 0, false, 0xfb6c182c336e54eb),
    (153, 25, 64, 0, false, 0xe3971ac68c75bc43),
    (154, 117, 256, 0, false, 0xb64e442db496d970),
    (155, 78, 128, 0, false, 0xb68f3249dab82457),
    (156, 25, 64, 0, false, 0x3f9bc6e32ad6f869),
    (157, 90, 128, 0, false, 0xc71dabaabfd4aa8b),
    (158, 1, 16, 0, false, 0x2ea626db3958a63e),
    (159, 66, 128, 0, false, 0x5141c03a615061eb),
    (160, 71, 128, 0, false, 0xca6defd456e4f8e7),
    (161, 94, 128, 2, false, 0xfe2436942a0af218),
    (162, 363, 512, 0, false, 0xa51292f336c28c38),
    (163, 126, 256, 0, false, 0x6374f09da43aa1d5),
    (164, 63, 128, 0, false, 0xa885507435aad425),
    (165, 55, 128, 1, false, 0xe66a79109f1b2030),
    (166, 202, 512, 0, false, 0x2d71704e7bd4878e),
    (167, 13, 64, 1, false, 0xe0142457b057a6e2),
    (168, 867, 2048, 0, false, 0x12b572272cd384bd),
    (169, 39, 64, 0, false, 0xee3bd8f345ead532),
    (170, 246, 512, 0, false, 0x30c04bec636d6f1c),
    (171, 95, 128, 2, false, 0xd39dd3f64bde4315),
    (172, 120, 256, 0, false, 0x321a396844d83057),
    (173, 27, 64, 1, false, 0x86b17b4f373d3c58),
    (174, 98, 256, 0, false, 0x0e9e2fea20ee2620),
    (175, 244, 512, 0, false, 0x4f9d63de718a4961),
    (176, 59, 128, 0, false, 0x4010ec5b6b78a78d),
    (177, 84, 128, 0, false, 0x11119df94c610a04),
    (178, 64, 128, 0, false, 0x5b076928c2343249),
    (179, 35, 64, 0, false, 0x0c5a6ee3d2485574),
    (180, 169, 256, 0, false, 0xe7df22ab4e55a406),
    (181, 65, 128, 0, false, 0x48030e1eaae1744a),
    (182, 177, 256, 0, false, 0xfbe339576dface10),
    (183, 125, 256, 12, false, 0x5b24a61c7031a0f2),
    (184, 158, 256, 0, false, 0x47bd5bd015d8134b),
    (185, 54, 128, 0, false, 0xd52e6fd3f8727e5c),
    (186, 27, 64, 0, false, 0x3761d73d549815c5),
    (187, 74, 128, 0, false, 0x700956dbf2e44ff6),
    (188, 296, 512, 0, false, 0xee1f977b42beef9b),
    (189, 164, 256, 9, false, 0x6ac6a70787c5f34a),
    (190, 103, 256, 0, false, 0x4eb50eff382ea920),
    (191, 68, 128, 1, false, 0x9c0e00e567ba98d5),
    (192, 162, 256, 0, false, 0x0e82051946e9e8f4),
    (193, 119, 256, 0, false, 0xf952503b51776fa5),
    (194, 29, 64, 0, false, 0x4fa871dd58fc87e2),
    (195, 33, 64, 0, false, 0x0e8a1cc53d894d71),
    (196, 57, 128, 0, false, 0xc200d85b237c00ca),
    (197, 86, 128, 1, false, 0x34b5c481c40c2cbd),
    (198, 225, 512, 0, false, 0xf01416c7c7c47443),
    (199, 96, 128, 0, false, 0xe42bc7a6f05efab3),
    (200, 151, 256, 0, false, 0x1f4c381339c06456),
    (201, 75, 128, 0, false, 0x8b8e6d61d7fec9ef),
    (202, 56, 128, 0, false, 0xe83a56e0e3ee05ec),
    (203, 94, 128, 0, false, 0xa6b5a80ae6229bf3),
    (204, 75, 128, 0, false, 0xeb47f8dfce557afc),
    (205, 127, 256, 0, false, 0x5ada087d08f532b9),
    (206, 273, 512, 0, false, 0xfc9609476b1bcb05),
    (207, 65, 128, 0, false, 0x38e35b57b76dd482),
    (208, 103, 256, 0, false, 0xd61ade94b438ba91),
    (209, 18, 32, 0, false, 0x1fc9503814d25671),
    (210, 242, 512, 0, false, 0x6ac6d4779502f622),
    (211, 41, 64, 0, false, 0x19e18e5c64cf1d90),
    (212, 391, 1024, 0, false, 0x1f02fec1950d10f1),
    (213, 104, 256, 6, false, 0xaf034feda3236e55),
    (214, 24, 64, 0, false, 0x988f14475f4768a3),
    (215, 30, 64, 0, false, 0xf2d51d60c1f089f0),
    (216, 225, 512, 0, false, 0x6c28c7fb47121df3),
    (217, 226, 512, 0, false, 0x6b7871ed63f71dbc),
    (218, 1, 16, 0, false, 0x490ada21e6ed023e),
    (219, 95, 128, 2, false, 0x378ab4aaff49e730),
    (220, 109, 256, 0, false, 0xf0100e22cf92cea3),
    (221, 36, 64, 1, false, 0xdd3dce7ecf53ef67),
    (222, 75, 128, 0, false, 0x2f766d426de03033),
    (223, 89, 128, 0, false, 0x6b8987bcff20cdf0),
    (224, 63, 128, 0, false, 0x2eb3ad6013491dbb),
    (225, 134, 256, 0, false, 0x52dc810d8503998a),
    (226, 80, 128, 0, false, 0x2b94a1a1f2d4f2ef),
    (227, 56, 128, 1, false, 0x5778eb0ba894dfba),
    (228, 363, 512, 0, false, 0xbd950a3748cee3f2),
    (229, 123, 256, 0, false, 0x0276699c8bae25e0),
    (230, 262, 512, 0, false, 0x6d73d424989a94b1),
    (231, 123, 256, 0, false, 0x4023036dd6af9f5e),
    (232, 18, 32, 0, false, 0xff379422a6ccdb02),
    (233, 64, 128, 0, false, 0x50167411e2083ecf),
    (234, 578, 1024, 0, false, 0x4410e78b3c3dbd60),
    (235, 44, 64, 0, false, 0xfff856c43d1d3ad0),
    (236, 86, 128, 0, false, 0xdcb37145877d3fb9),
    (237, 42, 64, 0, false, 0x7dd122e4190a0747),
    (238, 135, 256, 0, false, 0xddcb985db3b2f1e5),
    (239, 81, 128, 7, false, 0x27b6e2a63df7ed40),
    (240, 49, 128, 0, false, 0x8dea94f5796ebae9),
    (241, 187, 256, 0, false, 0x1cc00b20176a9582),
    (242, 208, 512, 0, false, 0x17cc542c947cdc29),
    (243, 34, 64, 1, false, 0xe576fafcbe4020f1),
    (244, 66, 128, 0, false, 0xdca37b647b8397c9),
    (245, 84, 128, 5, false, 0xdd00b8ea89acc6a3),
    (246, 507, 1024, 0, false, 0xa00ca386afdfc625),
    (247, 62, 128, 0, false, 0x2e6efdf5c5e84454),
    (248, 323, 512, 0, false, 0x7716ba984c9f4499),
    (249, 73, 128, 2, false, 0x8e866ba7c65a059b),
    (250, 143, 256, 0, false, 0xa2ee04fd8825205f),
    (251, 14, 64, 1, false, 0xae857e6b113a123e),
    (252, 18, 32, 0, false, 0xc273bda60e6f960c),
    (253, 71, 128, 0, false, 0x1d1e3df0fc074b26),
    (254, 58, 128, 0, false, 0x2e7346899975001e),
    (255, 112, 256, 0, false, 0x179d068eecf19b43),
    (256, 96, 256, 0, false, 0xc48c85005f0ba6db),
    (257, 30, 64, 0, false, 0x5c18891a4fe9b3ad),
    (258, 81, 128, 0, false, 0x4aa17dfb6b39c980),
    (259, 231, 512, 0, false, 0xad78a34ba2053714),
    (260, 178, 256, 0, false, 0x003509f2f1fda0fe),
    (261, 104, 256, 0, false, 0x7908bef7be634b87),
    (262, 89, 128, 0, false, 0xc3ac3068a9cf7537),
    (263, 41, 64, 3, false, 0x11eb8544e58bdf1c),
    (264, 675, 1024, 0, false, 0x3b0400ce9061dd8c),
    (265, 90, 128, 0, false, 0x03d3ba747bcd7b8c),
    (266, 301, 512, 0, false, 0x5cffa94c97dab7fc),
    (267, 143, 256, 0, false, 0x0977fc32f802edb4),
    (268, 111, 256, 0, false, 0x55ced202c728cdd5),
    (269, 59, 128, 4, false, 0x6485253af4b6b0dc),
    (270, 18, 32, 0, false, 0x403afd31e8ef5ff8),
    (271, 132, 256, 0, false, 0xe35b473f13ec1422),
    (272, 26, 64, 0, false, 0xa25d22e03c3ef1ba),
    (273, 132, 256, 2, false, 0x600176381345421e),
    (274, 127, 256, 0, false, 0x530ec00c97a5c5ca),
    (275, 63, 128, 4, false, 0x0fdcfb3e0acd23b6),
    (276, 81, 128, 0, false, 0x6a475fb230f77349),
    (277, 37, 64, 0, false, 0x22087328e5d94b25),
    (278, 1, 16, 0, false, 0xb24aa49ad43757f5),
    (279, 54, 128, 0, false, 0x1e8d8b9ff25104fd),
    (280, 42, 64, 0, false, 0xc9e8f8c39904bf71),
    (281, 82, 128, 0, false, 0x5f02fd0896953c0c),
    (282, 675, 1024, 0, false, 0x46884eab73ebc12f),
    (283, 229, 512, 0, false, 0xb2d7cb609cc798ef),
    (284, 63, 128, 0, false, 0x433c7495daba4a83),
    (285, 43, 64, 1, false, 0xc37f83ba3e2e1858),
    (286, 109, 256, 0, false, 0x1775a4691ab0712c),
    (287, 84, 128, 0, false, 0x7d243faf105e7e5f),
    (288, 50, 128, 0, false, 0x655334251bf5858c),
    (289, 90, 128, 0, false, 0x2fc0bcec4e6cee5e),
    (290, 264, 512, 0, false, 0x045c329fcca9f52c),
    (291, 82, 128, 4, false, 0xdbce39df7d17de04),
    (292, 57, 128, 0, false, 0xedc3e5cbdaa0e0dd),
    (293, 10, 16, 0, false, 0xeed4ec16301f5b84),
    (294, 242, 512, 0, false, 0x2b67c8c794a5f34e),
    (295, 126, 256, 0, false, 0xdb13a8ae11690d58),
    (296, 113, 256, 0, false, 0xdbacde8af91d0f1a),
    (297, 71, 128, 1, false, 0xdb1513d80e2147ee),
    (298, 28, 64, 0, false, 0x1c3723333cb3c4a3),
    (299, 30, 64, 1, false, 0xa61a479d1d22e771),
    (1000, 63, 128, 0, false, 0xcc6856ce963021ed),
    (1001, 675, 1024, 0, false, 0x6667fd6fce7aaf2f),
    (1002, 188, 256, 0, false, 0xd29cd6bd8b5ab9e7),
    (1003, 578, 1024, 0, false, 0xf12704dca1242176),
    (1004, 83, 128, 0, false, 0x992241e20c62f1dc),
    (1005, 9, 16, 0, false, 0x0365dea654c487c2),
    (1006, 21, 32, 0, false, 0x6b8975f88ad2c136),
    (1007, 7, 16, 0, false, 0xac5803b3ff1f1c43),
    (1008, 263, 512, 0, false, 0xbb5f2a8d57e9e3ba),
];
