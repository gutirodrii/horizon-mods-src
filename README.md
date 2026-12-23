# Mods for Horizon

Native mods for [Horizon](https://github.com/horizon-rust/horizon), written in Rust, and content mods, made of data only. Each folder is one mod.

| Mod | What it does |
| --- | --- |
| [Advanced Spawners](advanced_spawners) | Craftable spawners you set with a spawn egg and upgrade with materials. |
| [Better Enchants](better_enchants) | Enchantments go to higher levels with a bigger effect, and tooltips show the real damage and protection. |
| [Block Preview](block_preview) | Shows a ghost of the block in your hand where it would be placed, with its real orientation. |
| [Building Wand](building_wand) | A wand that builds lines, walls, floors and cubes from two points, using blocks you carry. |
| [Chest Finder](chest_finder) | Search for an item in nearby chests, barrels and shulker boxes without opening them. |
| [Coffin](coffin) | When you die, your items wait in a coffin at the place of your death. |
| [Colored Bars](colored_bars) | The armour and heart bars keep filling with new colours once they are full. |
| [Compact Blocks](compact_blocks) | Pack 9 blocks into 1, up to three times, and unpack them whenever you want. |
| [Custom Skin](custom_skin) | Use a PNG file from your computer as your skin; other players with the mod see it too. |
| [Durability Alerts](durability_alerts) | Warns you on screen before a tool, weapon or piece of armour breaks. |
| [Dynamic Light](dynamic_light) | Torches and other light-emitting blocks light the way while you hold them. |
| [Equipment HUD](equipment_hud) | Keeps your armour and both hands on screen with their durability. |
| [Inventory Trash](inventory_trash) | A trash slot beside your inventory, with the last item recoverable. |
| [Liftcraft](liftcraft) | Working elevators with a cabin, doors, call panels and floor selection. |
| [Magnet Inventory](magnet_inventory) | An item magnet that pulls nearby dropped items towards you while you hold it. |
| [Mobs Arena](mobs_arena) | PvE arenas in five days against Zombies, Skeletons and Spiders, each ending with a boss. |
| [Oniricraft](oniricraft) | Sleep and enter a distorted dream of the place around your bed, full of anomalies to find. |
| [Portable Crafting](portable_crafting) | A portable workbench: open a 3x3 crafting table anywhere. |
| [Shulker Preview](shulker_preview) | See what a shulker box holds in its tooltip, without placing it. |
| [Smart Inventory](smart_inventory) | Sort, Quick Stack, Restock and Deposit All buttons for your inventory and chests. |
| [Tree Feller](tree_feller) | Lumberjack, an axe enchantment that fells a whole tree, leaves included, when you break its base. |
| [Waila](waila) | Shows what block or creature you are looking at, its mod, its health and the right tool. |
| [World Map & Waypoints](world_map_waypoints) | A world map that fills in as you explore, with waypoints and a navigation HUD. |

## Build

In a mod's folder:

```sh
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/<id>.hmod
```

## Licence

MIT, see [LICENSE](LICENSE).
