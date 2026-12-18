"""debug"""
NAME = "zz_zbiome"
AREA = "debug"
ORACLE = "RouterOracle"
PROBE = "router"


def corpus():
    for (x, y, z) in [(549, 37, 635), (556, 84, 634), (544, 94, 631), (543, 96, 629), (544, 96, 628)]:
        for dx in (-2, 0, 2):
            for dz in (-2, 0, 2):
                yield f"zbiome overworld 12345 {x + dx} {y} {z + dz}"
