"""debug: biome source at the cells around the cmd01 arena (seed 12345)"""
NAME = "zz_biome_cells"
AREA = "debug"
ORACLE = "RouterOracle"
PROBE = "router"


def corpus():
    for qy in range(46, 58):
        for qx in range(0, 8):
            for qz in range(0, 8):
                yield f"biome overworld 12345 {qx} {qy} {qz}"
