#!/usr/bin/env python3
"""Writes the datafix fixtures (crates/pumpkin-world/src/datafix/fixtures/*.txt): old-format inputs and what the vanilla
26.4 DataFixers make of them (tools/parity/datafix_oracle.sh). One line = TYPE, DataVersion, input SNBT, vanilla SNBT."""
import contextlib
import io
import json
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE.parents[1] / "crates/pumpkin-world/src/datafix/fixtures"


def items():
    # item fixtures of the pre-componentization form (1.20.1 = 3465)
    items = []
    def it(id, tag=None, count=1, v=3465):
        s = '{id:"minecraft:%s",Count:%db' % (id, count)
        if tag: s += ',tag:{%s}' % tag
        items.append((v, s + '}'))
    it("stone", None, 64)
    it("grass", None, 3)
    it("scute"); it("chain"); it("sweet_berries"); it("pottery_shard_archer", v=3218); it("angler_pottery_shard", v=3438); it("suspicious_sand", v=3218)
    it("diamond_sword", 'Damage:5,RepairCost:3,Unbreakable:1b,Enchantments:[{id:"minecraft:sharpness",lvl:3s},{id:"sweeping",lvl:2s}]')
    it("diamond_sword", 'Damage:0,HideFlags:127,Enchantments:[{id:"minecraft:sharpness",lvl:300}]')
    it("diamond_pickaxe", 'Enchantments:[{}]')
    it("enchanted_book", 'StoredEnchantments:[{id:"minecraft:mending",lvl:1s}],HideFlags:32')
    it("leather_helmet", 'display:{color:255,Name:\'{"text":"Red","italic":false,"color":"red"}\',Lore:[\'"a"\',\'{"text":"b","bold":"true"}\']},Trim:{material:"minecraft:gold",pattern:"minecraft:sentry"},HideFlags:64')
    it("leather_boots", 'display:{},HideFlags:4')
    it("stick", 'CustomModelData:5,Foo:1,CanDestroy:["minecraft:stone","#minecraft:logs","minecraft:oak_stairs[facing=east]","minecraft:chest{Lock:\\"a\\"}"],CanPlaceOn:["grass"]')
    it("chest", 'BlockEntityTag:{Items:[{Slot:3b,id:"minecraft:grass",Count:2b}],Lock:"key",LootTable:"minecraft:chests/igloo_chest",LootTableSeed:4L,CustomName:\'"Box"\',id:"minecraft:chest"}')
    it("shulker_box", 'BlockEntityTag:{Items:[{Slot:0b,id:"minecraft:stone",Count:1b}]},display:{Name:\'{"translate":"x"}\'}')
    it("white_banner", 'BlockEntityTag:{Patterns:[{Pattern:"mr",Color:14},{Pattern:"bri",Color:0}],id:"minecraft:banner"}')
    it("shield", 'BlockEntityTag:{Base:11,Patterns:[{Pattern:"cre",Color:15}]}')
    it("shield", 'BlockEntityTag:{Base:0}')
    it("decorated_pot", 'BlockEntityTag:{sherds:["minecraft:angler_pottery_sherd","minecraft:brick","minecraft:blade_pottery_sherd","minecraft:brick"],id:"minecraft:decorated_pot"}')
    it("beehive", 'BlockEntityTag:{Bees:[{EntityData:{id:"minecraft:bee",Health:10.0f},TicksInHive:5,MinOccupationTicks:600}]},BlockStateTag:{honey_level:"5"}')
    it("oak_sign", 'BlockStateTag:{waterlogged:"true"},BlockEntityTag:{front_text:{messages:[\'{"text":"hi"}\',\'""\',\'""\',\'""\']},id:"minecraft:sign"}')
    it("spawner", 'BlockEntityTag:{Delay:20s,id:"minecraft:mob_spawner"}')
    it("note_block", 'BlockEntityTag:{note_block_sound:"minecraft:ui.button.click"}')
    it("player_head", 'SkullOwner:"Notch"')
    it("player_head", 'SkullOwner:{Name:"Bob",Id:[I;1,2,3,4],Properties:{textures:[{Value:"abc",Signature:"sig"}]}}')
    it("potion", 'Potion:"minecraft:swiftness",CustomPotionColor:255,CustomPotionEffects:[{Id:1b,Amplifier:1b,Duration:100,ShowParticles:0b,HiddenEffect:{Id:1b,Duration:200}}]')
    it("splash_potion", 'Potion:"minecraft:empty"')
    it("tipped_arrow", 'Potion:"minecraft:poison"', 8)
    it("suspicious_stew", 'Effects:[{EffectId:23b,EffectDuration:60}]')
    it("suspicious_stew", 'effects:[{id:"minecraft:blindness",duration:80}]')
    it("writable_book", 'pages:["one","two"],filtered_pages:{"1":"t~o"}')
    it("written_book", 'title:"T",filtered_title:"F",author:"me",generation:1,resolved:1b,pages:[\'{"text":"p1","clickEvent":{"action":"run_command","value":"/say hi"},"hoverEvent":{"action":"show_text","contents":"h"}}\',\'"p2"\',"not json"]')
    it("firework_rocket", 'Fireworks:{Flight:2b,Explosions:[{Type:1b,Colors:[I;1,2],FadeColors:[I;3],Trail:1b,Flicker:1b}]}')
    it("firework_star", 'Explosion:{Type:4b,Colors:[I;255]},HideFlags:32')
    it("crossbow", 'Charged:1b,ChargedProjectiles:[{id:"minecraft:arrow",Count:1b}]')
    it("bundle", 'Items:[{id:"minecraft:grass",Count:2b}]')
    it("filled_map", 'map:7,Decorations:[{type:26b,id:"+",x:100.0d,z:-20.0d,rot:180.0d}],display:{MapColor:5393476}')
    it("filled_map", 'map:2,display:{Name:\'{"translate":"filled_map.monument"}\'}')
    it("goat_horn", 'instrument:"minecraft:ponder_goat_horn"')
    it("goat_horn", 'SoundVariant:2', v=3093)
    it("knowledge_book", 'Recipes:["minecraft:torch"]')
    it("debug_stick", 'DebugProperty:{"minecraft:oak_stairs":"facing"}')
    it("compass", 'LodestonePos:{X:1,Y:2,Z:3},LodestoneDimension:"minecraft:overworld",LodestoneTracked:1b')
    it("compass", 'LodestoneTracked:0b')
    it("axolotl_bucket", 'Variant:2,Health:14.0f,NoAI:1b,Age:5,HuntingCooldown:3L')
    it("tropical_fish_bucket", 'BucketVariantTag:117506305')
    it("salmon_bucket", 'Health:3.0f')
    it("armor_stand", 'EntityTag:{id:"minecraft:armor_stand",ShowArms:1b,HandItems:[{id:"minecraft:grass",Count:1b},{}]}')
    it("pig_spawn_egg", 'EntityTag:{id:"minecraft:cow"}', v=3105)
    it("cow_spawn_egg", 'EntityTag:{id:"minecraft:cow",CustomName:\'"Bess"\'}')
    it("diamond_chestplate", 'AttributeModifiers:[{AttributeName:"minecraft:generic.armor",Name:"x",Amount:2.0d,Operation:0,UUID:[I;1,2,3,4],Slot:"chest"},{AttributeName:"generic.movement_speed",Name:"y",Amount:0.5d,Operation:2,UUID:[I;5,6,7,8]}]')
    it("ominous_bottle", 'Foo:1b')
    it("white_banner", 'BlockEntityTag:{Patterns:[{Pattern:"mr",Color:9}],id:"minecraft:banner"},display:{Name:\'{"color":"gold","translate":"block.minecraft.ominous_banner"}\'}')
    it("apple", 'display:{Name:\'{"text":""}\'}')

    # the component forms of 1.21.x (4189 = 1.21.4)
    def c(id, comps, v=3839, count=1):
        items.append((v, '{id:"minecraft:%s",count:%d,components:{%s}}' % (id, count, comps)))
    c("stick", '"minecraft:custom_name":\'{"text":"a","clickEvent":{"action":"open_url","value":"https://a.b"}}\',"minecraft:lore":[\'"x"\'],"minecraft:custom_model_data":3,"minecraft:hide_tooltip":{}')
    c("apple", '"minecraft:food":{nutrition:4,saturation:2.4f,eat_seconds:0.8f,effects:[{effect:{id:"minecraft:speed"},probability:0.5f}],using_converts_to:{id:"minecraft:bowl",count:1}},"minecraft:fire_resistant":{}')
    c("iron_sword", '"minecraft:attribute_modifiers":{modifiers:[{type:"minecraft:generic.attack_damage",uuid:[I;1,2,3,4],name:"a",amount:1.0d,operation:"add_value",slot:"mainhand"}],show_in_tooltip:0b},"minecraft:enchantments":{levels:{"minecraft:sharpness":2},show_in_tooltip:0b}')
    c("diamond_sword", '"minecraft:unbreakable":{show_in_tooltip:0b},"minecraft:dyed_color":{rgb:5,show_in_tooltip:0b},"minecraft:trim":{material:"minecraft:gold",pattern:"minecraft:sentry",show_in_tooltip:0b},"minecraft:hide_additional_tooltip":{},"minecraft:enchantments":{levels:{"minecraft:sweeping":2}}', v=3700)
    c("diamond_sword", '"minecraft:can_break":{predicates:[{blocks:"minecraft:grass"}],show_in_tooltip:0b},"minecraft:stored_enchantments":{levels:{}},"minecraft:jukebox_playable":{song:"minecraft:cat",show_in_tooltip:0b}', v=3955)
    c("elytra", '"minecraft:equippable":{slot:"chest",model:"minecraft:elytra"},"minecraft:consumable":{}', v=4175)
    c("chest", '"minecraft:lock":"abc","minecraft:block_entity_data":{id:"minecraft:chest",Lock:"q"},"minecraft:container":[{slot:0,item:{id:"minecraft:chain",count:1}}]', v=4060)
    c("red_bed", '"minecraft:block_entity_data":{id:"minecraft:bed"},"minecraft:block_state":{facing:"north"}', v=4600)
    c("tropical_fish_bucket", '"minecraft:bucket_entity_data":{BucketVariantTag:117506305,Health:2.0f}', v=4189)
    c("axolotl_bucket", '"minecraft:bucket_entity_data":{Variant:3}', v=4189)
    c("salmon_bucket", '"minecraft:bucket_entity_data":{type:"large"}', v=4189)
    c("painting", '"minecraft:entity_data":{id:"minecraft:painting",variant:"minecraft:kebab"}', v=4189)
    c("trident", '"minecraft:consumable":{animation:"spear"}', v=4600)
    c("filled_map", '"minecraft:map_id":1,"minecraft:map_color":5,"minecraft:map_decorations":{"+":{type:"minecraft:mansion",x:1.0d,z:2.0d,rotation:180.0f}},"minecraft:item_name":\'{"translate":"filled_map.mansion"}\'', v=4600)
    c("map", '"minecraft:item_name":{translate:"item.minecraft.buried_treasure_map"}', v=5010)
    c("filled_map", '"minecraft:item_name":{translate:"filled_map.buried_treasure"},"minecraft:map_id":2', v=4900)
    c("ocean_explorer_map", '"minecraft:map_id":2', v=5010)
    c("decorated_pot", '"minecraft:pot_decorations":["minecraft:angler_pottery_sherd","minecraft:brick","minecraft:blade_pottery_sherd","minecraft:brick"]', v=4600)
    c("stick", '"minecraft:swing_animation":{type:"stab",duration:5},"minecraft:custom_data":{id:"minecraft:grass",Count:1b}', v=5000)
    c("shears", '"minecraft:equippable":{slot:"head"},"minecraft:consumable":{}', v=5100)
    c("player_head", '"minecraft:profile":{name:"a"},"minecraft:block_transformer":{},"minecraft:tooltip_style":"a:b"', v=4600)
    c("compass", '"minecraft:lodestone_target":{pos:{X:1,Y:2,Z:3},dimension:"minecraft:overworld",tracked:1b}', v=3819)
    c("white_banner", '"minecraft:banner_patterns":[{pattern:"minecraft:rhombus",color:"cyan"}],"minecraft:item_name":\'{"translate":"block.minecraft.ominous_banner"}\',"minecraft:hide_additional_tooltip":{}', v=3955)
    c("writable_book", '"minecraft:written_book_content":{title:{raw:"t"},author:"a",pages:[{raw:\'{"text":"p"}\'}]}', v=3955)
    # stacks inside `show_item` hovers of text components
    def hover(v, event, key="hoverEvent"):
        text = json.dumps({"text": "a", key: event}).replace("\\", "\\\\").replace("'", "\\'")
        if v < 3818:
            items.append((v, "{id:\"minecraft:stick\",Count:1b,tag:{display:{Name:'%s'}}}" % text))
        else:
            items.append((v, "{id:\"minecraft:stick\",count:1,components:{\"minecraft:custom_name\":'%s'}}" % text))
    tag = '{Damage:5,Enchantments:[{id:"sharpness",lvl:3s}],display:{Name:\'{"text":"n"}\'}}'
    hover(3465, {"action": "show_item", "contents": {"id": "grass", "count": 2, "tag": tag}})
    hover(3465, {"action": "show_item", "contents": "chain"})
    hover(3465, {"action": "show_item", "value": '{id:"minecraft:stone",Count:3b}'})
    hover(3953, {"action": "show_item", "contents": {"id": "minecraft:diamond_sword", "count": 2, "components": {
        "minecraft:enchantments": {"levels": {"minecraft:sweeping": 2}}, "minecraft:custom_name": '"n"',
        "minecraft:attribute_modifiers": {"modifiers": [{"type": "generic.max_health", "id": "a:b", "amount": 1.0,
                                                          "operation": "add_value"}]}, "!minecraft:lore": {}}}})
    hover(4200, {"action": "show_item", "contents": {"id": "minecraft:chain", "count": 3, "components": {
        "minecraft:can_break": {"predicates": [{"blocks": "minecraft:grass"}]}, "minecraft:hide_additional_tooltip": {},
        "minecraft:lock": "k", "minecraft:enchantments": {"levels": {"minecraft:sweeping": 2}, "show_in_tooltip": False},
        "minecraft:container": [{"slot": 0, "item": {"id": "minecraft:chain", "count": 1}}]}}})
    hover(3465, {"action": "show_entity", "value": '{name:"a"}'})
    hover(4200, {"action": "show_item", "contents": {"id": "minecraft:stone"}})
    items.append((4500, '{id:"minecraft:stick",count:1,components:{"minecraft:custom_name":{text:"a",hover_event:{action:"show_item",'
                  'id:"minecraft:chain",count:1,components:{"minecraft:container":[{slot:0,item:{id:"minecraft:chain",count:1}}]}}}}}'))
    for v, s in items:
        print("ITEM_STACK\t%d\t%s" % (v, s))



def entities():
    out=[]
    def e(id, body, v=3465, t="ENTITY"):
        out.append((t, v, '{id:"minecraft:%s",%s}' % (id, body)))
    def be(id, body, v=3465):
        out.append(("BLOCK_ENTITY", v, '{id:"minecraft:%s",x:1,y:2,z:3,%s}' % (id, body)))
    e("zombie", 'HandItems:[{id:"minecraft:grass",Count:1b},{}],ArmorItems:[{},{},{},{id:"minecraft:iron_helmet",Count:1b}],HandDropChances:[0.5f,0.085f],ArmorDropChances:[0.085f,0.085f,0.085f,0.2f],CustomName:\'{"text":"Old Zed","bold":"true"}\',Attributes:[{Name:"minecraft:generic.max_health",Base:30.0d,Modifiers:[{Name:"Random spawn bonus",Amount:0.5d,Operation:1,UUID:[I;1,2,3,4]}]},{Name:"minecraft:zombie.spawn_reinforcements",Base:0.1d},{Name:"forge:swim_speed",Base:1.0d}],ActiveEffects:[{Id:1b,Amplifier:1b,Duration:600,ShowParticles:1b,HiddenEffect:{Id:2b,Duration:5},FactorCalculationData:{effect_changed_timestamp:3}}],FallDistance:2.0f,Leash:{X:1,Y:2,Z:3}')
    e("villager", 'Offers:{Recipes:[{buy:{id:"minecraft:wheat",Count:20b},buyB:{id:"minecraft:air",Count:0b},sell:{id:"minecraft:scute",Count:1b}}]},Inventory:[{id:"minecraft:chain",Count:2b},{}]')
    e("zombie_villager", 'VillagerData:{level:2,profession:"minecraft:farmer",type:"minecraft:plains"}')
    e("cat", 'CatType:8')
    e("cat", 'variant:"minecraft:british"', v=3093)
    e("frog", 'Variant:1', v=3086)
    e("painting", 'Motive:"minecraft:kebab",Facing:2b,TileX:1,TileY:2,TileZ:3', v=3089)
    e("goat", '', v=3090)
    e("horse", 'ArmorItem:{id:"minecraft:iron_horse_armor",Count:1b},SaddleItem:{id:"minecraft:saddle",Count:1b},Tame:1b,ArmorItems:[{},{},{id:"minecraft:iron_horse_armor",Count:1b},{}],ArmorDropChances:[0.085f,0.085f,2.0f,0.085f]')
    e("llama", 'DecorItem:{id:"minecraft:red_carpet",Count:1b},ChestedHorse:1b,Items:[{Slot:2b,id:"minecraft:stone",Count:1b}]')
    e("donkey", 'ChestedHorse:1b,SaddleItem:{id:"minecraft:saddle",Count:1b},Items:[{Slot:2b,id:"minecraft:stone",Count:1b},{Slot:16b,id:"minecraft:stone",Count:1b}]')
    e("pig", 'Saddle:1b')
    e("strider", 'Saddle:0b')
    e("wolf", 'Attributes:[{Name:"minecraft:generic.max_health",Base:20.0d}],Health:10.0f,Owner:[I;1,2,3,4],CollarColor:3b')
    e("wolf", 'Health:8.0f')
    e("arrow", 'Potion:"minecraft:poison",CustomPotionEffects:[{Id:1b,Duration:5}],Color:5,inBlockState:{Name:"minecraft:grass"}')
    e("spectral_arrow", '')
    e("trident", 'Trident:{id:"minecraft:trident",Count:1b,tag:{Damage:2}}')
    e("potion", 'Item:{id:"minecraft:lingering_potion",Count:1b,tag:{Potion:"minecraft:poison"}}')
    e("potion", 'Potion:{id:"minecraft:splash_potion",Count:1b}', v=3000)
    e("area_effect_cloud", 'Potion:"minecraft:poison",Color:5,Effects:[{Id:1b,Duration:3}],Particle:"minecraft:dust 1.0 0.5 0.0 1.0",Duration:600')
    e("area_effect_cloud", 'Particle:"minecraft:entity_effect"')
    e("tnt", 'Fuse:40s,BlockState:{Name:"minecraft:grass_block"}')
    e("tnt_minecart", 'TNTFuse:40')
    e("boat", 'Type:"bamboo"')
    e("chest_boat", 'Type:"spruce",Items:[{Slot:0b,id:"minecraft:grass",Count:1b}]')
    e("salmon", '')
    e("bee", 'HivePos:{X:1,Y:2,Z:3},FlowerPos:{X:4,Y:5,Z:6}')
    e("end_crystal", 'BeamTarget:{X:1,Y:2,Z:3}')
    e("wandering_trader", 'WanderTarget:{X:1,Y:2,Z:3}')
    e("pillager", 'PatrolTarget:{X:1,Y:2,Z:3},Leash:{UUID:[I;1,2,3,4]}')
    e("vex", 'BoundX:1,BoundY:2,BoundZ:3,LifeTicks:20')
    e("phantom", 'AX:1,AY:2,AZ:3,Size:2')
    e("turtle", 'HomePosX:1,HomePosY:2,HomePosZ:3,TravelPosX:0,HasEgg:1b')
    e("item_frame", 'TileX:1,TileY:2,TileZ:3,Item:{id:"minecraft:filled_map",Count:1b,tag:{map:1}},Facing:2b')
    e("mooshroom", 'Type:"brown",EffectId:23b,EffectDuration:100')
    e("falling_block", 'BlockState:{Name:"minecraft:chain",Properties:{axis:"x"}},TileEntityData:{id:"minecraft:chest",Items:[{Slot:0b,id:"minecraft:grass",Count:1b}]}')
    e("enderman", 'carriedBlockState:{Name:"minecraft:grass"}')
    e("block_display", 'block_state:{Name:"minecraft:chain"}')
    e("item_display", 'item:{id:"minecraft:grass",Count:1b}')
    e("text_display", 'text:\'{"text":"x","clickEvent":{"action":"run_command","value":"/a"}}\'')
    e("chest_minecart", 'Items:[{Slot:0b,id:"minecraft:grass",Count:1b}],DisplayState:{Name:"minecraft:chain"}')
    e("item", 'Item:{id:"minecraft:grass",Count:5b}')
    e("armor_stand", 'ArmorItems:[{},{},{},{}],HandItems:[{},{}]')
    e("creeper", t="ENTITY_TREE", body='Passengers:[{id:"minecraft:pig",Saddle:1b}]')
    e("copper_golem", '', v=4533)
    e("llama", 'equipment:{body:{id:"minecraft:red_carpet",count:1}},body_armor_drop_chance:2.0f', v=3955)
    e("horse", 'body_armor_item:{id:"minecraft:iron_horse_armor",count:1},body_armor_drop_chance:2.0f,Attributes:[{Name:"minecraft:generic.max_health",Base:3.0d,Modifiers:[{UUID:[I;1,2,3,4],Name:"x",Amount:1.0d,Operation:0}]}]', v=3839)
    e("zombie", 'ArmorItems:[{},{},{},{id:"minecraft:iron_helmet",count:1}],HandItems:[{},{}],Attributes:[{Name:"minecraft:horse.jump_strength",Base:0.5d}]', v=3700)
    for n in ["villager","bee","allay","llama","piglin_brute","warden"]:
        e(n, 'attributes:[{id:"minecraft:follow_range",base:16.0d},{id:"minecraft:nameplate_distance",base:1.0d}]', v=4100)
    be("sign", 'Text1:\'{"text":"a"}\',Text2:\'"b"\',Text3:\'{"text":""}\',Text4:\'{"text":""}\',Color:"red",GlowingText:1b,FilteredText1:\'{"text":"f"}\'', v=3465)
    be("sign", 'Text1:\'{"text":"a"}\'', v=3465)
    be("sign", 'front_text:{messages:[\'{"text":"a","clickEvent":{"action":"run_command","value":"/x"}}\',\'""\',\'""\',\'""\'],has_glowing_text:0b,color:"black"},back_text:{messages:[\'""\',\'""\',\'""\',\'""\'],color:"black",has_glowing_text:0b},is_waxed:0b', v=3955)
    be("suspicious_sand", 'loot_table:"x",item:{id:"minecraft:air",Count:1b}', v=3400)
    be("suspicious_sand", 'LootTable:"x",LootTableSeed:5L', v=3400)
    be("brushable_block", 'item:{id:"minecraft:grass",Count:1b}')
    be("decorated_pot", 'shards:["minecraft:pottery_shard_archer","minecraft:brick","minecraft:brick","minecraft:brick"]', v=3400)
    be("decorated_pot", 'sherds:["minecraft:angler_pottery_sherd","minecraft:brick","minecraft:blade_pottery_sherd","minecraft:brick"],item:{id:"minecraft:grass",Count:1b}')
    be("beacon", 'Primary:1,Secondary:10,Levels:4,Lock:"k",CustomName:\'"B"\'')
    be("beacon", 'Primary:-1,Secondary:0')
    be("chest", 'Items:[{Slot:0b,id:"minecraft:grass",Count:1b,tag:{Damage:1}}],CustomName:\'{"text":"C"}\',Lock:""')
    be("beehive", 'Bees:[{EntityData:{id:"minecraft:bee",HivePos:{X:1,Y:2,Z:3}},TicksInHive:5,MinOccupationTicks:600}],FlowerPos:{X:1,Y:2,Z:3}')
    be("end_gateway", 'ExitPortal:{X:1,Y:2,Z:3},Age:5L')
    be("banner", 'Patterns:[{Pattern:"mr",Color:14}],CustomName:\'{"color":"gold","translate":"block.minecraft.ominous_banner"}\'')
    be("skull", 'SkullOwner:{Name:"Bob",Id:[I;1,2,3,4],Properties:{textures:[{Value:"abc"}]}}')
    be("skull", 'SkullOwner:"Notch",ExtraType:"x"')
    be("jukebox", 'RecordItem:{id:"minecraft:music_disc_cat",Count:1b},TickCount:100L,RecordStartTick:30L,IsPlaying:1b')
    be("furnace", 'BurnTime:5s,CookTime:6s,CookTimeTotal:200s,Items:[{Slot:0b,id:"minecraft:grass",Count:1b}],RecipesUsed:{"minecraft:stick":1}')
    be("lectern", 'Book:{id:"minecraft:written_book",Count:1b,tag:{pages:[\'"x"\'],title:"t",author:"a"}},Page:0')
    be("campfire", 'Items:[{Slot:0b,id:"minecraft:grass",Count:1b}]')
    be("mob_spawner", 'SpawnData:{entity:{id:"minecraft:zombie",HandItems:[{id:"minecraft:grass",Count:1b},{}]}},SpawnPotentials:[{weight:1,data:{entity:{id:"minecraft:pig",Saddle:1b}}}]')
    be("trial_spawner", 'spawn_range:4,total_mobs:6.0f,spawn_potentials:[],ticks_between_spawn:40', v=3823)
    be("command_block", 'CustomName:\'{"text":"@"}\',LastOutput:\'{"text":"hi","extra":[{"text":"x"}]}\',Command:"say"')
    be("enchanting_table", 'CustomName:\'"E"\'')
    be("chiseled_bookshelf", 'Items:[{Slot:0b,id:"minecraft:book",Count:1b}]')
    be("sign", 'front_text:{messages:["a","","",""]}', v=5000)
    be("bed", '', v=4700)
    be("hopper", 'Lock:"abc",TransferCooldown:1', v=4000)
    for t,v,s in out:
        print("%s\t%d\t%s" % (t,v,s))



def chunks():
    sec='{Y:0b,block_states:{palette:[{Name:"minecraft:grass"},{Name:"minecraft:chain",Properties:{axis:"x",waterlogged:"false"}},{Name:"minecraft:creaking_heart",Properties:{active:"true",axis:"y"}},{Name:"minecraft:test_block",Properties:{test_block_mode:"log"}},{Name:"minecraft:air"}],data:[L;0L]},biomes:{palette:["minecraft:deep_warm_ocean","minecraft:plains"],data:[L;0L]},BlockLight:[B;1B],SkyLight:[B;1B]}'
    def chunk(v, status, extra=""):
        print('CHUNK\t%d\t{xPos:0,zPos:0,yPos:-4,Status:"%s",isLightOn:1b,sections:[%s],__context:{dimension:"minecraft:overworld"},LastUpdate:5L,InhabitedTime:3L,block_ticks:[{i:"minecraft:grass",x:1,y:2,z:3,t:4,p:0}],fluid_ticks:[{i:"minecraft:flowing_water",x:1,y:2,z:3,t:4,p:0}],Heightmaps:{WORLD_SURFACE:[L;0L]},structures:{starts:{},References:{}},block_entities:[{id:"minecraft:chest",x:0,y:0,z:0,Items:[{Slot:0b,id:"minecraft:grass",Count:1b}]}]%s}' % (v, status, sec, extra))
    chunk(2860, "full")
    chunk(3465, "minecraft:full", ',blending_data:{min_section:-4,max_section:20}')
    chunk(3465, "liquid_carvers")
    chunk(3465, "heightmaps")
    chunk(4189, "minecraft:carvers")
    chunk(5000, "minecraft:noise", ',below_zero_retrogen:{target_status:"minecraft:spawn"}')
    chunk(5000, "minecraft:full")
    # 1.18 structure names become configured structures picked from the chunk's biomes (2970)
    names = ("village mineshaft shipwreck ocean_ruin ruined_portal pillager_outpost mansion jungle_pyramid desert_pyramid igloo "
             "swamp_hut stronghold monument fortress endcity buried_treasure nether_fossil bastion_remnant unknown_thing").split()
    for n, biomes in enumerate((["plains"], ["desert", "plains"], ["badlands", "beach", "warm_ocean"], ["savanna"], ["snowy_plains"],
                                ["taiga", "desert", "taiga"], ["jungle"], ["meadow"], ["lukewarm_ocean"], ["snowy_beach"])):
        palettes = ",".join('{Y:%db,biomes:{palette:["minecraft:%s"]}}' % (y, b) for y, b in enumerate(biomes))
        starts = ",".join('%s:{id:"%s",ChunkX:0,ChunkZ:0,Children:[]}' % (s, s.capitalize() if n % 2 else s) for s in names)
        refs = ",".join("%s:[L;%dL]" % (s, i + 1) for i, s in enumerate(names))
        print('CHUNK\t2860\t{xPos:0,zPos:0,yPos:-4,Status:"full",sections:[%s],__context:{dimension:"minecraft:overworld"},'
              'structures:{starts:{%s,village2:{id:"INVALID"}},References:{%s,monument2:[L;]}}}' % (palettes, starts, refs))



def level():
    rules = "announceAdvancements blockExplosionDropDecay commandBlockOutput commandModificationBlockLimit disableElytraMovementCheck disableRaids doDaylightCycle doEntityDrops doFireTick allowFireTicksAwayFromPlayer doImmediateRespawn doInsomnia doLimitedCrafting doMobLoot doMobSpawning doPatrolSpawning doTileDrops doTraderSpawning doVinesSpread doWardenSpawning doWeatherCycle drowningDamage enderPearlsVanishOnDeath fallDamage fireDamage forgiveDeadPlayers freezeDamage globalSoundEvents keepInventory lavaSourceConversion logAdminCommands maxCommandChainLength maxCommandForkCount maxEntityCramming mobExplosionDropDecay mobGriefing naturalRegeneration playersNetherPortalCreativeDelay playersNetherPortalDefaultDelay playersSleepingPercentage projectilesCanBreakBlocks randomTickSpeed reducedDebugInfo sendCommandFeedback showDeathMessages snowAccumulationHeight spawnRadius spectatorsGenerateChunks tntExplosionDropDecay universalAnger waterSourceConversion spawnChunkRadius minecartMaxSpeed tntExplodes pvp locatorBar spawnerBlocksEnabled spawnMonsters".split()
    def val(r):
        ints={"commandModificationBlockLimit":"40000","maxCommandChainLength":"70000","maxCommandForkCount":"60000","maxEntityCramming":"25","playersNetherPortalCreativeDelay":"2","playersNetherPortalDefaultDelay":"81","playersSleepingPercentage":"50","randomTickSpeed":"4","snowAccumulationHeight":"2","spawnRadius":"11","spawnChunkRadius":"2","minecartMaxSpeed":"9"}
        return ints.get(r,"false")
    gr=",".join('%s:"%s"'%(r,val(r)) for r in rules)
    print('LEVEL\t3465\t{GameRules:{%s},Difficulty:3b,DifficultyLocked:1b,SpawnX:1,SpawnY:70,SpawnZ:2,SpawnAngle:90.0f,DayTime:13000L,Time:99L,clearWeatherTime:5,rainTime:6,thunderTime:7,raining:1b,thundering:0b,BorderCenterX:1.0d,BorderCenterZ:2.0d,BorderSize:500.0d,BorderSizeLerpTarget:400.0d,BorderSizeLerpTime:10L,BorderSafeZone:3.0d,BorderDamagePerBlock:0.5d,BorderWarningBlocks:7.0d,BorderWarningTime:8.0d,WanderingTraderSpawnDelay:100,WanderingTraderSpawnChance:50,DragonFight:{DragonKilled:1b,PreviouslyKilled:1b,NeedsStateScanning:0b,Gateways:[1,2],ExitPortalLocation:{X:1,Y:2,Z:3},Dragon:[I;1,2,3,4],IsRespawning:0b},ScheduledEvents:[{Name:"a",TriggerTime:5L,Callback:{Type:"minecraft:function",Name:"a:b"}}],CustomBossEvents:{"a:b":{Name:\'{"text":"Bar"}\',Color:"red",Overlay:"progress",Value:1,Max:10,Visible:1b,DarkenScreen:0b,PlayBossMusic:0b,CreateWorldFog:0b,Players:[]}},WorldGenSettings:{seed:5L,bonus_chest:0b,generate_features:1b,dimensions:{"minecraft:overworld":{type:"minecraft:overworld",generator:{type:"minecraft:noise",settings:"minecraft:overworld",biome_source:{type:"minecraft:multi_noise",preset:"minecraft:overworld"}}}}},Player:{Dimension:"minecraft:overworld"},LevelName:"w",version:19133,allowCommands:1b,DataPacks:{Enabled:["vanilla","update_1_20"],Disabled:[]},enabled_features:["minecraft:vanilla","minecraft:bundle"]}' % gr)
    print('PLAYER\t3465\t{Inventory:[{Slot:100b,id:"minecraft:iron_boots",Count:1b},{Slot:-106b,id:"minecraft:grass",Count:1b},{Slot:0b,id:"minecraft:chain",Count:1b}],EnderItems:[{Slot:0b,id:"minecraft:scute",Count:1b}],SpawnX:1,SpawnY:2,SpawnZ:3,SpawnAngle:5.0f,SpawnDimension:"minecraft:overworld",SpawnForced:1b,enteredNetherPosition:{x:1.0d,y:2.0d,z:3.0d},SleepingX:1,SleepingY:2,SleepingZ:3,ActiveEffects:[{Id:1b,Duration:5}],Attributes:[{Name:"minecraft:generic.max_health",Base:20.0d}],recipeBook:{recipes:["minecraft:grass"],toBeDisplayed:[]},RootVehicle:{Attach:[I;1,2,3,4],Entity:{id:"minecraft:boat",Type:"oak"}},ShoulderEntityLeft:{id:"minecraft:parrot",Variant:1},warden_spawn_tracker:{warning_level:1},SelectedItem:{id:"minecraft:grass",Count:1b},FallDistance:1.0f,LastDeathLocation:{dimension:"minecraft:overworld",pos:[I;1,2,3]}}')
    print('PLAYER\t4400\t{respawn:{pos:[I;1,2,3],angle:4.0f,dimension:"minecraft:overworld"}}')
    print('SAVED_DATA_SCOREBOARD\t3465\t{data:{DisplaySlots:{slot_1:"a",slot_3:"b"},Objectives:[{Name:"a",CriteriaName:"dummy",DisplayName:\'{"text":"A"}\',RenderType:"integer"}],PlayerScores:[{Name:"p",Objective:"a",Score:5,Locked:0b}],Teams:[{Name:"t",DisplayName:\'{"text":"T"}\',MemberNamePrefix:\'""\',MemberNameSuffix:\'""\',Players:["p"]}]}}')
    print('SAVED_DATA_RAIDS\t3465\t{data:{Raids:[{Id:1,Started:1b,Active:1b,TicksActive:5L,BadOmenLevel:2,GroupsSpawned:1,PreRaidTicks:3,PostRaidTicks:4,TotalHealth:5.0f,NumGroups:7,Status:"ongoing",CX:1,CY:2,CZ:3,HeroesOfTheVillage:[]}],NextAvailableID:2,Tick:100}}')
    print('SAVED_DATA_MAP_DATA\t3465\t{data:{dimension:"minecraft:overworld",xCenter:0,zCenter:0,scale:0b,colors:[B;0B],banners:[{Pos:{X:1,Y:2,Z:3},Color:"red",Name:\'{"text":"B"}\'}],frames:[{Pos:{X:1,Y:2,Z:3},Rotation:90,EntityId:5}]}}')
    print('SAVED_DATA_TICKETS\t3465\t{data:{Forced:[L;4294967297L,-4294967295L]}}')
    print('SAVED_DATA_RANDOM_SEQUENCES\t3465\t{data:{"minecraft:a":{source:{seed_lo:1L,seed_hi:2L}}}}')



def templates():
    """Structure templates as data packs of 1.13 to 1.17 ship them."""
    with open(HERE / "datafix_templates.txt") as f:
        print(f.read(), end="")


def trial_chambers():
    """1.21 chunks hold vanilla's trial chamber configs inline (4061 turns them into registry ids)."""
    def snbt(v):
        if isinstance(v, dict):
            # entity data keeps the types of the data pack it came from: a flag is a byte
            return "{%s}" % ",".join("%s:%s" % (json.dumps(k), "1b" if k == "IsBaby" else snbt(x)) for k, x in v.items())
        if isinstance(v, list):
            return "[%s]" % ",".join(snbt(x) for x in v)
        if isinstance(v, float):
            return "%sf" % v
        return json.dumps(v)
    configs = json.loads((HERE.parents[1] / "crates/pumpkin-world/src/datafix/trial_chambers.json").read_text())
    for n, (normal, ominous) in enumerate(configs.values()):
        if n == 0:
            normal = dict(normal, total_mobs=99.0)  # no vanilla config: stays inline
        print('BLOCK_ENTITY\t3953\t{id:"minecraft:trial_spawner",x:0,y:0,z:0,normal_config:%s,ominous_config:%s}'
              % (snbt(normal), snbt(ominous)))


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for make in (items, entities, chunks, level, templates, trial_chambers):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            make()
        lines = [line for line in buf.getvalue().splitlines() if line]
        run = subprocess.run([str(HERE / "datafix_oracle.sh")], input="\n".join(lines) + "\n", capture_output=True,
                             text=True, check=True)
        results = [line for line in run.stdout.splitlines() if line.startswith(("OK ", "ERROR "))]
        assert len(results) == len(lines), (make.__name__, len(results), len(lines))
        bad = [r for r in results if r.startswith("ERROR ")]
        assert not bad, bad
        text = "".join(f"{line}\t{result[3:]}\n" for line, result in zip(lines, results))
        (OUT / f"{make.__name__}.txt").write_text(text)
        print(make.__name__, len(lines))


if __name__ == "__main__":
    main()
