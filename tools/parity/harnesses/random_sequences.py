"""RandomSequences (loot tables and `/random`): seed derivation from world seed, salt, include_world_seed /
include_sequence_id and the sequence id (MD5), per-sequence state advancement, reset / reset with options / clear /
new defaults, and the saved-data codec (`random_sequences.dat`: encode, decode with absent optional fields, round trip
keeping the stream position). Real vanilla `net.minecraft.world.RandomSequences` vs `pumpkin_core::world::random_sequences`."""
import random as pyrandom

NAME = "random_sequences"
AREA = "RandomSequences (ITEM-07 loot RNG, CMD-06 /random)"
ORACLE = "RandomSequencesOracle"
PROBE = "random_sequences"

SEEDS = [0, 1, -1, 4242, 123456789, 2**63 - 1, -2**63, -4172144997902289642, 0x6A09E667F3BCC909, 0x9E3779B97F4A7C15 - 2**64]
IDS = ["minecraft:blocks/oak_leaves", "minecraft:blocks/gravel", "minecraft:entities/zombie", "minecraft:chests/simple_dungeon",
       "minecraft:gameplay/fishing", "minecraft:archaeology/desert_pyramid", "parity:seq", "foo:bar/baz", "minecraft:a",
       "blocks/stone", "x", "my_pack:loot/deeply/nested/path_with_numbers_0123456789", "minecraft:"]
KINDS = ["l", "i", "z", "f", "d", "g", "b1", "b2", "b6", "b7", "b16", "b100", "b1000000", "b2147483647", "r1_6", "r-5_5",
         "r-2147483648_-2", "r0_2147483646"]


def corpus():
    rng = pyrandom.Random(0x5E9)
    out = []
    for ws in SEEDS:
        for sid in IDS:
            out.append(f"{ws} " + " ".join(f"draw:{sid}:{k}" for k in KINDS * 2))
            out.append(f"{ws} " + " ".join(f"draw:{sid}:g" for _ in range(9)) + " load " + " ".join(f"draw:{sid}:g" for _ in range(3)))
        # several sequences interleaved: independent streams
        ops = [f"draw:{rng.choice(IDS)}:{rng.choice(KINDS)}" for _ in range(60)]
        out.append(f"{ws} " + " ".join(ops) + " keys save")
        # reset, options, defaults, clear
        for salt in (0, 1, -1, 7, 2**31 - 1, -2**31):
            for wsf in (0, 1):
                for sidf in (0, 1):
                    out.append(f"{ws} draw:parity:a:l draw:parity:a:l reseto:parity:a:{salt}:{wsf}:{sidf} draw:parity:a:l draw:parity:a:b100 save "
                               f"reset:parity:a draw:parity:a:l defaults:{salt}:{wsf}:{sidf} draw:parity:a:l draw:parity:b:l keys clear draw:parity:a:l "
                               f"draw:minecraft:blocks/stone:i save clear clear keys")
    # random op mixes, with save/load in between (state survives the codec)
    simple = ["clear", "keys", "save", "load"]
    for n in range(500):
        ws = rng.choice(SEEDS + [rng.randrange(-2**63, 2**63)])
        ops = []
        for _ in range(rng.randrange(1, 40)):
            r = rng.random()
            sid = rng.choice(IDS)
            if r < 0.7:
                ops.append(f"draw:{sid}:{rng.choice(KINDS)}")
            elif r < 0.78:
                ops.append(f"reset:{sid}")
            elif r < 0.84:
                ops.append(f"reseto:{sid}:{rng.randrange(-2**31, 2**31)}:{rng.randint(0, 1)}:{rng.randint(0, 1)}")
            elif r < 0.88:
                ops.append(f"defaults:{rng.randrange(-1000, 1000)}:{rng.randint(0, 1)}:{rng.randint(0, 1)}")
            else:
                ops.append(rng.choice(simple))
        out.append(f"{ws} " + " ".join(ops) + " save")
    # decoding saved data: absent optional fields, explicit false, ids without namespace, all-zero state
    for ws in SEEDS[:4]:
        for wsf in ("_", "0", "1"):
            for sidf in ("_", "0", "1"):
                for entries in ("", "minecraft:blocks/stone=1,2", "minecraft:x=0,0;foo:bar=-1,9223372036854775807", "plain=5,-5"):
                    out.append(f"{ws} decode:3:{wsf}:{sidf}:{entries} save draw:minecraft:x:l draw:foo:bar:l draw:minecraft:plain:l "
                               f"draw:minecraft:blocks/stone:l draw:new:seq:l save keys")
    return out
