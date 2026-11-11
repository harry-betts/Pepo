"""Runtime crafting transmute recipes against vanilla CraftingInput and Recipe codecs."""
import json
import random
import zipfile

NAME = "crafting_transmute"
AREA = "pumpkin-inventory crafting transmute matching and assembly"
ORACLE = "CraftingOracle"
PROBE = "crafting"


def minecraft_crafting_data():
    # Build cases from the installed 26.3 recipe and item-tag assets so the corpus tracks the
    # oracle's actual supported inputs instead of duplicating recipe/tag membership by hand.
    import lab

    with zipfile.ZipFile(lab.jar()) as jar:
        recipes = {}
        for path in sorted(name for name in jar.namelist()
                           if name.startswith("data/minecraft/recipe/") and name.endswith(".json")):
            recipe = json.loads(jar.read(path))
            group = recipe.get("group")
            if recipe.get("type") == "minecraft:crafting_transmute" and group in {
                "bundle_dye", "shulker_box_dye", "map_cloning",
            }:
                recipe_id = path.rsplit("/", 1)[1][:-5]
                recipes[recipe_id] = recipe

        def tag_items(tag):
            path = f"data/minecraft/tags/item/{tag}.json"
            return [item.removeprefix("minecraft:") for item in json.loads(jar.read(path))["values"]]

        return (
            [(recipe_id, recipe) for recipe_id, recipe in recipes.items()
             if recipe.get("group") == "bundle_dye"],
            [(recipe_id, recipe) for recipe_id, recipe in recipes.items()
             if recipe.get("group") == "shulker_box_dye"],
            tag_items("bundles"),
            tag_items("shulker_boxes"),
            next(recipe_id for recipe_id, recipe in recipes.items()
                 if recipe.get("group") == "map_cloning"),
        )


def grid(width, height, entries):
    slots = [None] * (width * height)
    for x, y, stack in entries:
        slots[y * width + x] = stack
    return slots


def stack(item, count=1, components=None):
    out = {"id": "minecraft:" + item, "count": count}
    if components:
        out["components"] = components
    return out


def case(recipe, width, height, slots):
    return f"{recipe} {width} {height} " + json.dumps(slots, separators=(",", ":"), sort_keys=True)


def corpus():
    rng = random.Random(0xC4AF7)
    bundle_recipes, shulker_recipes, bundle_inputs, shulker_inputs, map_recipe = minecraft_crafting_data()

    def metadata(kind, index):
        components = {}
        if index % 3 == 0:
            components["minecraft:custom_name"] = {
                "text": f"{kind} record {index}",
            }
        if kind == "bundle" and index % 4 == 0:
            components["minecraft:bundle_contents"] = [
                stack("diamond", 1 + index % 4),
                stack("written_book", components={
                    "minecraft:custom_name": {"text": f"book {index}"},
                }),
            ]
        if kind == "shulker_box" and index % 2 == 0:
            components["minecraft:container"] = [
                {"slot": 0, "item": stack("diamond", 1 + index % 7)},
                {"slot": 13, "item": stack("written_book", components={
                    "minecraft:custom_name": {"text": f"book {index}"},
                })},
                {"slot": 26, "item": stack("amethyst_shard", 1 + index % 5)},
            ]
        return components

    # The 32 data-driven dye recipes accept every member of their ingredient tag. Each recipe
    # gets all 17 base/colored inputs, including its no-op recolor, at deterministic positions.
    serial = 0
    for kind, recipes, variants in (
        ("bundle", bundle_recipes, bundle_inputs),
        ("shulker_box", shulker_recipes, shulker_inputs),
    ):
        for recipe, recipe_data in recipes:
            dye = recipe_data["material"].removeprefix("minecraft:")
            for input_variant in variants:
                width = height = rng.choice((2, 3))
                input_slot, material_slot = rng.sample(range(width * height), 2)
                input_components = metadata(kind, serial)
                input_stack = stack(
                    input_variant,
                    components=input_components or None,
                )
                material_stack = stack(dye, rng.choice((1, 2, 64)))
                slots = [None] * (width * height)
                slots[input_slot] = input_stack
                slots[material_slot] = material_stack
                yield case(recipe, width, height, slots)
                serial += 1

    # Map cloning counts occupied material slots, not individual items in material stacks.
    for material_slots in range(1, 9):
        for material_stack_count in (1, 64):
            for source_count in (1, 3):
                slot_order = rng.sample(range(9), material_slots + 1)
                source_components = {"minecraft:map_id": 1000 + material_slots * 10 + source_count}
                if (material_slots + source_count) % 2 == 0:
                    source_components["minecraft:custom_name"] = {
                        "text": f"map {material_slots}-{source_count}",
                    }
                slots = [None] * 9
                slots[slot_order[0]] = stack(
                    "filled_map", source_count, source_components,
                )
                for slot in slot_order[1:]:
                    slots[slot] = stack("map", material_stack_count)
                yield case("map_cloning", 3, 3, slots)

    # Invalid inputs are unambiguous for these targets: no competing recipes accept these grids.
    for recipes, variants in (
        (bundle_recipes, bundle_inputs),
        (shulker_recipes, shulker_inputs),
    ):
        recipe, _ = recipes[0]
        base = variants[0]
        material = next(
            data["material"].removeprefix("minecraft:")
            for recipe_id, data in recipes
            if recipe_id == recipe
        )
        yield case(recipe, 2, 2, grid(2, 2, [(0, 0, stack(base))]))
        yield case(recipe, 2, 2, grid(2, 2, [
            (0, 0, stack(base)),
            (1, 1, stack(base)),
        ]))
        # Transmute recipes accept exactly one input and one material stack.
        yield case(recipe, 2, 2, grid(2, 2, [
            (0, 0, stack(base)),
            (1, 0, stack(material)),
            (0, 1, stack(material)),
        ]))
        yield case(recipe, 2, 2, grid(2, 2, [
            (0, 0, stack(base)),
            (1, 0, stack(material)),
            (0, 1, stack("apple")),
        ]))
    yield case(map_recipe, 3, 3, grid(3, 3, [
        (1, 1, stack("filled_map", 1, {"minecraft:map_id": 71})),
    ]))
    yield case(map_recipe, 3, 3, grid(3, 3, [
        (0, 0, stack("map")),
        (1, 1, stack("map")),
    ]))
    yield case(map_recipe, 3, 3, grid(3, 3, [
        (0, 0, stack("filled_map", 1, {"minecraft:map_id": 72})),
        (1, 1, stack("filled_map", 1, {"minecraft:map_id": 73})),
        (2, 2, stack("map")),
    ]))
    # The map recipe also rejects unrelated occupied slots, but preserves input metadata
    # without requiring an explicit map_id patch in this synthetic inventory fixture.
    yield case(map_recipe, 3, 3, grid(3, 3, [
        (0, 0, stack("filled_map", 1)),
        (1, 1, stack("map")),
        (2, 2, stack("apple")),
    ]))
    yield case(map_recipe, 3, 3, grid(3, 3, [
        (0, 0, stack("filled_map", 1)),
        (1, 1, stack("map")),
    ]))
