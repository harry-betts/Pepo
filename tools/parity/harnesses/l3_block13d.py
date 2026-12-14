"""BLOCK-13d: blocks inside a nether portal frame that block (or do not block) its creation.

Runs the `portals.py` section 4 instances of the `redstone_world` corpus by themselves (the full corpus is not part of the
evidence cycle): 27 block kinds in every interior cell of a 2x3 frame on both axes before the fire is placed (`portal_inner_*`,
including `tall_grass[half=lower]` placed by command, the former exclusion of this row), and water or lava that flows into
the frame from the side or from above before or after ignition (`portal_flow_*`). Vanilla and Pumpkin are compared block by
block after the instance's tick count, as in `redstone_world`. `REDSTONE_ONLY` set by the caller narrows the run further.
"""
import os

NAME = "l3_block13d"
AREA = "BLOCK-13d portal interior blocks (redstone_world corpus subset `portal_inner_`, `portal_flow_`)"
ONLY = "portal_inner_,portal_flow_"


def run(lab, fresh=False, show=8):
    import redstone_world as rw
    mine = ONLY.split(",")
    asked = [n for n in os.environ.get("REDSTONE_ONLY", "").split(",") if n and any(n.startswith(m) for m in mine)]
    os.environ["REDSTONE_ONLY"] = ",".join(asked) or ONLY
    os.environ.setdefault("REDSTONE_SHARDS", "2")
    return rw.run(lab, fresh, show)
