"""Per block-state flags (legacy solid, air, replaceable, face sturdiness) used by block predicates and features."""
NAME = "block_flags"
AREA = "pumpkin-data block state flags (is_solid / is_air / replaceable / is_side_solid)"
ORACLE = "BlockFlagsOracle"
PROBE = "block_flags"


def corpus():
    yield from (str(i) for i in range(0, 32000))
