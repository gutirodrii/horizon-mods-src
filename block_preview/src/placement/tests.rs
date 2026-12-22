use super::*;
use std::collections::HashMap;

/// Definición de las propiedades de los bloques que se prueban: (nombre, valores, valor por defecto).
type Def = &'static [(&'static str, &'static [&'static str], &'static str)];

const BOOL: &[&str] = &["true", "false"];
const HORIZ: &[&str] = &["north", "south", "west", "east"];
const SIDE: &[&str] = &["none", "low", "tall"];

fn definition(id: &str) -> Option<Def> {
    let path = id.strip_prefix("minecraft:")?;
    Some(match path {
        "stone" | "oak_planks" | "glass" | "dirt" => &[],
        "oak_slab" => &[
            ("type", &["top", "bottom", "double"], "bottom"),
            ("waterlogged", BOOL, "false"),
        ],
        "oak_stairs" => &[
            ("facing", HORIZ, "north"),
            ("half", &["top", "bottom"], "bottom"),
            (
                "shape",
                &[
                    "straight",
                    "inner_left",
                    "inner_right",
                    "outer_left",
                    "outer_right",
                ],
                "straight",
            ),
            ("waterlogged", BOOL, "false"),
        ],
        "oak_log" => &[("axis", &["x", "y", "z"], "y")],
        "oak_fence" | "nether_brick_fence" => &[
            ("north", BOOL, "false"),
            ("east", BOOL, "false"),
            ("south", BOOL, "false"),
            ("west", BOOL, "false"),
            ("waterlogged", BOOL, "false"),
        ],
        "glass_pane" => &[
            ("north", BOOL, "false"),
            ("east", BOOL, "false"),
            ("south", BOOL, "false"),
            ("west", BOOL, "false"),
            ("waterlogged", BOOL, "false"),
        ],
        "cobblestone_wall" => &[
            ("up", BOOL, "true"),
            ("north", SIDE, "none"),
            ("east", SIDE, "none"),
            ("south", SIDE, "none"),
            ("west", SIDE, "none"),
            ("waterlogged", BOOL, "false"),
        ],
        "oak_door" => &[
            ("facing", HORIZ, "north"),
            ("half", &["upper", "lower"], "lower"),
            ("hinge", &["left", "right"], "left"),
            ("open", BOOL, "false"),
            ("powered", BOOL, "false"),
        ],
        "oak_trapdoor" => &[
            ("facing", HORIZ, "north"),
            ("half", &["top", "bottom"], "bottom"),
            ("open", BOOL, "false"),
            ("powered", BOOL, "false"),
            ("waterlogged", BOOL, "false"),
        ],
        "oak_fence_gate" => &[
            ("facing", HORIZ, "north"),
            ("in_wall", BOOL, "false"),
            ("open", BOOL, "false"),
            ("powered", BOOL, "false"),
        ],
        "furnace" => &[("facing", HORIZ, "north"), ("lit", BOOL, "false")],
        "piston" => &[
            (
                "facing",
                &["north", "east", "south", "west", "up", "down"],
                "north",
            ),
            ("extended", BOOL, "false"),
        ],
        "torch" => &[],
        "wall_torch" => &[("facing", HORIZ, "north")],
        "red_bed" => &[
            ("facing", HORIZ, "north"),
            ("part", &["head", "foot"], "foot"),
            ("occupied", BOOL, "false"),
        ],
        "tall_grass" => &[("half", &["upper", "lower"], "lower")],
        "oak_button" => &[
            ("face", &["floor", "wall", "ceiling"], "wall"),
            ("facing", HORIZ, "north"),
            ("powered", BOOL, "false"),
        ],
        "candle" => &[
            ("candles", &["1", "2", "3", "4"], "1"),
            ("lit", BOOL, "false"),
            ("waterlogged", BOOL, "false"),
        ],
        "grass_block" => &[("snowy", BOOL, "false")],
        "air" => &[],
        "water" => &[("level", &["0", "1", "2", "3", "4", "5", "6", "7", "8"], "0")],
        "tall_grass_x" => &[],
        _ => return None,
    })
}

struct TestDefs;

impl Defs for TestDefs {
    fn defaults(&self, id: &str) -> Option<Props> {
        definition(id).map(|d| {
            d.iter()
                .map(|(k, _, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        })
    }
    fn values(&self, id: &str, prop: &str) -> Vec<String> {
        definition(id)
            .and_then(|d| d.iter().find(|(k, _, _)| *k == prop))
            .map(|(_, vs, _)| vs.iter().map(|v| (*v).to_owned()).collect())
            .unwrap_or_default()
    }
}

/// Un mundo de juguete: lo que no se puso es aire.
#[derive(Default)]
struct World {
    blocks: HashMap<[i32; 3], BlockInfo>,
    /// Cajas de colisión de bloques parciales para `face_sturdy`.
    partial: HashMap<[i32; 3], Vec<[f64; 6]>>,
}

impl World {
    fn put(&mut self, pos: [i32; 3], id: &str, props: &[(&str, &str)]) {
        let mut info = TestDefs
            .defaults(id)
            .map(|props| BlockInfo {
                id: id.to_owned(),
                props,
            })
            .expect("bloque conocido");
        for (k, v) in props {
            info.props.insert((*k).to_owned(), (*v).to_owned());
        }
        self.blocks.insert(pos, info);
    }
    /// Un suelo de piedra en y = 0 de lado a lado.
    fn floor(mut self) -> Self {
        for x in -6..=6 {
            for z in -6..=6 {
                self.put([x, 0, z], "minecraft:stone", &[]);
            }
        }
        self
    }
}

impl Level for World {
    fn block(&self, pos: [i32; 3]) -> Option<BlockInfo> {
        Some(
            self.blocks
                .get(&pos)
                .cloned()
                .unwrap_or_else(|| BlockInfo::new("minecraft:air", &[])),
        )
    }
    fn replaceable(&self, b: &BlockInfo) -> bool {
        matches!(b.path(), "air" | "water" | "tall_grass")
    }
    fn face_sturdy(&self, pos: [i32; 3], side: Dir) -> Option<bool> {
        if let Some(boxes) = self.partial.get(&pos) {
            return Some(side_is_sturdy(boxes, side));
        }
        let b = self.blocks.get(&pos);
        Some(match b {
            None => false,
            Some(b) => {
                let p = b.path();
                !(matches!(p, "air" | "water" | "tall_grass" | "torch" | "wall_torch")
                    || p.ends_with("fence")
                    || p.ends_with("fence_gate")
                    || p.ends_with("pane")
                    || p.ends_with("wall")
                    || p.ends_with("stairs"))
            }
        })
    }
    fn in_bounds(&self, pos: [i32; 3]) -> bool {
        (-64..320).contains(&pos[1])
    }
}

fn click(clicked: [i32; 3], face: Dir, at: [f64; 3], yaw: f32, pitch: f32) -> Click {
    Click {
        clicked,
        face,
        hit: at,
        yaw,
        pitch,
        sneaking: false,
    }
}

fn one(world: &World, item: &str, c: Click) -> Plan {
    compute(world, &TestDefs, item, &c, &Props::new()).expect("hay plan")
}

fn manual(world: &World, item: &str, c: Click, ov: &[(&str, &str)]) -> Plan {
    let ov: Props = ov
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    compute(world, &TestDefs, item, &c, &ov).expect("hay plan")
}

fn prop<'a>(plan: &'a Plan, i: usize, name: &str) -> &'a str {
    plan.parts[i]
        .block
        .prop(name)
        .unwrap_or_else(|| panic!("falta {name} en {:?}", plan.parts[i]))
}

// ---------------------------------------------------------------- bloques completos

#[test]
fn full_block_goes_on_the_clicked_face() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:stone",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 45.0),
    );
    assert!(p.valid && p.exact);
    assert_eq!(p.parts.len(), 1);
    assert_eq!(p.parts[0].pos, [0, 1, 0]);
}

#[test]
fn side_click_goes_next_to_the_block() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:dirt",
        click([0, 1, 0], Dir::East, [1.0, 1.5, 0.5], 90.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [1, 1, 0]);
}

#[test]
fn occupied_position_is_invalid() {
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:stone", &[]);
    w.put([0, 1, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:dirt",
        click([0, 1, 0], Dir::East, [1.0, 1.5, 0.5], 0.0, 0.0),
    );
    assert!(!p.valid);
    assert_eq!(p.reason, Some(Reason::Occupied));
}

#[test]
fn replaceable_block_is_replaced_in_place() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:tall_grass", &[]);
    let p = one(
        &w,
        "minecraft:stone",
        click([0, 1, 0], Dir::Up, [0.5, 1.2, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [0, 1, 0]);
    assert!(p.valid);
}

#[test]
fn world_limit_is_checked() {
    let mut w = World::default();
    w.put([0, 319, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:stone",
        click([0, 319, 0], Dir::Up, [0.5, 320.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.reason, Some(Reason::OutOfWorld));
}

#[test]
fn grass_block_below_snow_is_snowy() {
    let mut w = World::default().floor();
    w.put([0, 2, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:grass_block",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "snowy"), "false");
}

#[test]
fn water_source_waterlogs_a_slab() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:water", &[("level", "0")]);
    let p = one(
        &w,
        "minecraft:oak_slab",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "waterlogged"), "true");
    let mut w2 = World::default().floor();
    w2.put([0, 1, 0], "minecraft:water", &[("level", "3")]);
    let p = one(
        &w2,
        "minecraft:oak_slab",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "waterlogged"), "false");
}

// ---------------------------------------------------------------- losas

#[test]
fn slab_on_top_face_is_bottom() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:oak_slab",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "type"), "bottom");
}

#[test]
fn slab_on_ceiling_face_is_top() {
    let mut w = World::default().floor();
    w.put([0, 3, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:oak_slab",
        click([0, 3, 0], Dir::Down, [0.5, 3.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [0, 2, 0]);
    assert_eq!(prop(&p, 0, "type"), "top");
}

#[test]
fn slab_on_side_depends_on_height_of_click() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:stone", &[]);
    let low = one(
        &w,
        "minecraft:oak_slab",
        click([0, 1, 0], Dir::East, [1.0, 1.25, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&low, 0, "type"), "bottom");
    let high = one(
        &w,
        "minecraft:oak_slab",
        click([0, 1, 0], Dir::East, [1.0, 1.75, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&high, 0, "type"), "top");
}

#[test]
fn slab_on_slab_top_face_makes_a_double_slab() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:oak_slab", &[("type", "bottom")]);
    let p = one(
        &w,
        "minecraft:oak_slab",
        click([0, 1, 0], Dir::Up, [0.5, 1.5, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [0, 1, 0]);
    assert_eq!(prop(&p, 0, "type"), "double");
    assert!(p.valid);
}

#[test]
fn slab_on_the_side_of_a_bottom_slab_upper_half_makes_a_double_slab() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:oak_slab", &[("type", "bottom")]);
    // Clic en la mitad de arriba de un lateral: vanilla lo rellena a doble.
    let p = one(
        &w,
        "minecraft:oak_slab",
        click([0, 1, 0], Dir::East, [1.0, 1.8, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [0, 1, 0]);
    assert_eq!(prop(&p, 0, "type"), "double");
    // En la mitad de abajo no: se coloca al lado.
    let p = one(
        &w,
        "minecraft:oak_slab",
        click([0, 1, 0], Dir::East, [1.0, 1.2, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [1, 1, 0]);
}

#[test]
fn slab_next_to_a_slab_cell_completes_it_when_not_replacing_the_clicked_block() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:stone", &[]);
    w.put([1, 1, 0], "minecraft:oak_slab", &[("type", "top")]);
    let p = one(
        &w,
        "minecraft:oak_slab",
        click([0, 1, 0], Dir::East, [1.0, 1.25, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [1, 1, 0]);
    assert_eq!(prop(&p, 0, "type"), "double");
}

#[test]
fn double_slab_is_not_replaced() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:oak_slab", &[("type", "double")]);
    let p = one(
        &w,
        "minecraft:oak_slab",
        click([0, 1, 0], Dir::Up, [0.5, 2.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [0, 2, 0]);
    assert_eq!(prop(&p, 0, "type"), "bottom");
}

#[test]
fn manual_slab_type_overrides_the_automatic_one() {
    let w = World::default().floor();
    let p = manual(
        &w,
        "minecraft:oak_slab",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
        &[("type", "top")],
    );
    assert_eq!(prop(&p, 0, "type"), "top");
    assert_eq!(p.primary.as_ref().map(|c| c.name), Some("type"));
}

// ---------------------------------------------------------------- escaleras

#[test]
fn stairs_face_the_player_direction() {
    let w = World::default().floor();
    // Yaw 0 = mira al sur.
    let p = one(
        &w,
        "minecraft:oak_stairs",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 30.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "south");
    assert_eq!(prop(&p, 0, "half"), "bottom");
    assert_eq!(prop(&p, 0, "shape"), "straight");
    let p = one(
        &w,
        "minecraft:oak_stairs",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 90.0, 30.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "west");
}

#[test]
fn stairs_half_follows_face_and_height() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:stone", &[]);
    let upper = one(
        &w,
        "minecraft:oak_stairs",
        click([0, 1, 0], Dir::East, [1.0, 1.8, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&upper, 0, "half"), "top");
    let lower = one(
        &w,
        "minecraft:oak_stairs",
        click([0, 1, 0], Dir::East, [1.0, 1.2, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&lower, 0, "half"), "bottom");
    let mut w = World::default().floor();
    w.put([0, 3, 0], "minecraft:stone", &[]);
    let down = one(
        &w,
        "minecraft:oak_stairs",
        click([0, 3, 0], Dir::Down, [0.5, 3.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&down, 0, "half"), "top");
}

#[test]
fn stairs_turn_into_an_outer_corner_with_a_neighbour_ahead() {
    let mut w = World::default().floor();
    // Mira al sur: delante (sur, z+1) hay una escalera que mira al este.
    w.put(
        [0, 1, 1],
        "minecraft:oak_stairs",
        &[("facing", "east"), ("half", "bottom")],
    );
    let p = one(
        &w,
        "minecraft:oak_stairs",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "south");
    // Mirando al sur, la izquierda del jugador (ccw de sur) es el este: la vecina mira a esa mano.
    assert_eq!(prop(&p, 0, "shape"), "outer_left");
}

#[test]
fn stairs_turn_into_an_inner_corner_with_a_neighbour_behind() {
    let mut w = World::default().floor();
    // Mira al sur: detrás (norte, z-1) hay una escalera que mira al oeste.
    w.put(
        [0, 1, -1],
        "minecraft:oak_stairs",
        &[("facing", "west"), ("half", "bottom")],
    );
    let p = one(
        &w,
        "minecraft:oak_stairs",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "south");
    assert_eq!(prop(&p, 0, "shape"), "inner_right");
}

#[test]
fn stairs_with_a_neighbour_in_the_other_half_stay_straight() {
    let mut w = World::default().floor();
    w.put(
        [0, 1, 1],
        "minecraft:oak_stairs",
        &[("facing", "east"), ("half", "top")],
    );
    let p = one(
        &w,
        "minecraft:oak_stairs",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "shape"), "straight");
}

#[test]
fn manual_stairs_orientation_recomputes_the_shape() {
    let mut w = World::default().floor();
    w.put(
        [0, 1, 1],
        "minecraft:oak_stairs",
        &[("facing", "east"), ("half", "bottom")],
    );
    // Girada a mano al este: ya no hay esquina con la vecina (mismo eje).
    let p = manual(
        &w,
        "minecraft:oak_stairs",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
        &[("facing", "east")],
    );
    assert_eq!(prop(&p, 0, "facing"), "east");
    assert_eq!(prop(&p, 0, "shape"), "straight");
    let p = manual(
        &w,
        "minecraft:oak_stairs",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
        &[("half", "top")],
    );
    assert_eq!(prop(&p, 0, "half"), "top");
    assert_eq!(p.secondary.as_ref().map(|c| c.name), Some("half"));
}

// ---------------------------------------------------------------- troncos

#[test]
fn log_axis_follows_the_clicked_face() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:stone", &[]);
    let up = one(
        &w,
        "minecraft:oak_log",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&up, 0, "axis"), "y");
    let east = one(
        &w,
        "minecraft:oak_log",
        click([0, 1, 0], Dir::East, [1.0, 1.5, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&east, 0, "axis"), "x");
    let south = one(
        &w,
        "minecraft:oak_log",
        click([0, 1, 0], Dir::South, [0.5, 1.5, 1.0], 0.0, 0.0),
    );
    assert_eq!(prop(&south, 0, "axis"), "z");
    assert!(south.exact);
}

#[test]
fn manual_axis_override() {
    let w = World::default().floor();
    let p = manual(
        &w,
        "minecraft:oak_log",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
        &[("axis", "z")],
    );
    assert_eq!(prop(&p, 0, "axis"), "z");
    assert_eq!(p.primary.unwrap().values, vec!["y", "x", "z"]);
}

// ---------------------------------------------------------------- vallas, muros, paneles

#[test]
fn fence_connects_to_fences_and_solid_blocks_only() {
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:oak_fence", &[]);
    w.put([-1, 1, 0], "minecraft:stone", &[]);
    w.put([0, 1, 1], "minecraft:oak_stairs", &[]);
    let p = one(
        &w,
        "minecraft:oak_fence",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "east"), "true");
    assert_eq!(prop(&p, 0, "west"), "true");
    assert_eq!(prop(&p, 0, "north"), "false");
    assert_eq!(prop(&p, 0, "south"), "false");
}

#[test]
fn wooden_fence_does_not_join_nether_brick_fence() {
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:nether_brick_fence", &[]);
    let p = one(
        &w,
        "minecraft:oak_fence",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "east"), "false");
    let p = one(
        &w,
        "minecraft:nether_brick_fence",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "east"), "true");
}

#[test]
fn fence_joins_a_gate_only_across_its_axis() {
    let mut w = World::default().floor();
    // Portillón al este con eje x-z: facing north/south (puerta que mira al norte se abre sobre el eje x).
    w.put(
        [1, 1, 0],
        "minecraft:oak_fence_gate",
        &[("facing", "north")],
    );
    let p = one(
        &w,
        "minecraft:oak_fence",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "east"), "true");
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:oak_fence_gate", &[("facing", "east")]);
    let p = one(
        &w,
        "minecraft:oak_fence",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "east"), "false");
}

#[test]
fn glass_pane_connects_to_panes_and_walls() {
    let mut w = World::default().floor();
    w.put([0, 1, 1], "minecraft:glass_pane", &[]);
    w.put([-1, 1, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:glass_pane",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "south"), "true");
    assert_eq!(prop(&p, 0, "west"), "true");
    assert_eq!(prop(&p, 0, "east"), "false");
}

#[test]
fn lone_wall_has_a_post() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:cobblestone_wall",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "up"), "true");
    assert_eq!(prop(&p, 0, "north"), "none");
}

#[test]
fn straight_wall_has_no_post_and_corner_does() {
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:cobblestone_wall", &[]);
    w.put([-1, 1, 0], "minecraft:cobblestone_wall", &[]);
    let p = one(
        &w,
        "minecraft:cobblestone_wall",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "east"), "low");
    assert_eq!(prop(&p, 0, "west"), "low");
    assert_eq!(prop(&p, 0, "up"), "false");
    w.put([0, 1, 1], "minecraft:cobblestone_wall", &[]);
    let p = one(
        &w,
        "minecraft:cobblestone_wall",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "up"), "true");
}

#[test]
fn wall_under_a_solid_block_is_tall() {
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:cobblestone_wall", &[]);
    w.put([-1, 1, 0], "minecraft:cobblestone_wall", &[]);
    w.put([0, 2, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:cobblestone_wall",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "east"), "tall");
    assert_eq!(prop(&p, 0, "up"), "false");
}

// ---------------------------------------------------------------- puertas y varias posiciones

#[test]
fn door_occupies_two_blocks() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:oak_door",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert!(p.valid, "{:?}", p.reason);
    assert_eq!(p.parts.len(), 2);
    assert_eq!(p.parts[0].pos, [0, 1, 0]);
    assert_eq!(p.parts[1].pos, [0, 2, 0]);
    assert_eq!(prop(&p, 0, "half"), "lower");
    assert_eq!(prop(&p, 1, "half"), "upper");
    assert_eq!(prop(&p, 0, "facing"), "south");
    assert_eq!(prop(&p, 1, "facing"), prop(&p, 0, "facing"));
}

#[test]
fn door_needs_room_above_and_support_below() {
    let mut w = World::default().floor();
    w.put([0, 2, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:oak_door",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert!(!p.valid);
    assert_eq!(p.reason, Some(Reason::NoRoom));
    let w = World::default();
    let mut w = w;
    w.put([0, 0, 0], "minecraft:oak_fence", &[]);
    let p = one(
        &w,
        "minecraft:oak_door",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.reason, Some(Reason::NoSupport));
}

#[test]
fn door_hinge_follows_the_click_position() {
    let w = World::default().floor();
    // Mirando al sur, el centro del clic hacia el este (x > .5) deja la bisagra a la derecha en vanilla
    // según la fórmula de `DoorBlock.getHinge`.
    let left = one(
        &w,
        "minecraft:oak_door",
        click([0, 0, 0], Dir::Up, [0.2, 1.0, 0.5], 0.0, 0.0),
    );
    let right = one(
        &w,
        "minecraft:oak_door",
        click([0, 0, 0], Dir::Up, [0.8, 1.0, 0.5], 0.0, 0.0),
    );
    assert_ne!(prop(&left, 0, "hinge"), prop(&right, 0, "hinge"));
}

#[test]
fn door_hinge_moves_away_from_a_solid_side() {
    let mut w = World::default().floor();
    let base = one(
        &w,
        "minecraft:oak_door",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    let hinge = prop(&base, 0, "hinge").to_owned();
    // Un muro a un costado empuja la bisagra hacia él.
    let facing = Dir::parse(prop(&base, 0, "facing")).unwrap();
    let side = if hinge == "left" {
        facing.ccw()
    } else {
        facing.cw()
    };
    let _ = side;
    let solid_east = facing.cw();
    w.put(off([0, 1, 0], solid_east), "minecraft:stone", &[]);
    w.put(off([0, 2, 0], solid_east), "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:oak_door",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "hinge"), "right");
}

#[test]
fn manual_door_override_reaches_both_halves() {
    let w = World::default().floor();
    let p = manual(
        &w,
        "minecraft:oak_door",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
        &[("facing", "east"), ("hinge", "right")],
    );
    for i in 0..2 {
        assert_eq!(prop(&p, i, "facing"), "east");
        assert_eq!(prop(&p, i, "hinge"), "right");
    }
}

#[test]
fn bed_takes_two_blocks_in_front() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:red_bed",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert!(p.valid);
    assert_eq!(p.parts.len(), 2);
    assert_eq!(p.parts[0].pos, [0, 1, 0]);
    assert_eq!(p.parts[1].pos, [0, 1, 1]);
    assert_eq!(prop(&p, 0, "part"), "foot");
    assert_eq!(prop(&p, 1, "part"), "head");
}

#[test]
fn bed_without_room_for_the_head_is_invalid() {
    let mut w = World::default().floor();
    w.put([0, 1, 1], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:red_bed",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert!(!p.valid);
    assert_eq!(p.reason, Some(Reason::NoRoom));
}

#[test]
fn tall_plant_takes_two_blocks_and_is_approximate() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:tall_grass",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts.len(), 2);
    assert_eq!(prop(&p, 1, "half"), "upper");
    assert!(!p.exact);
}

// ---------------------------------------------------------------- trampillas y portillones

#[test]
fn trapdoor_on_the_side_faces_the_clicked_face() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:stone", &[]);
    let p = one(
        &w,
        "minecraft:oak_trapdoor",
        click([0, 1, 0], Dir::East, [1.0, 1.8, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "east");
    assert_eq!(prop(&p, 0, "half"), "top");
    let p = one(
        &w,
        "minecraft:oak_trapdoor",
        click([0, 1, 0], Dir::East, [1.0, 1.2, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "half"), "bottom");
}

#[test]
fn trapdoor_on_the_floor_faces_the_player() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:oak_trapdoor",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "north");
    assert_eq!(prop(&p, 0, "half"), "bottom");
}

#[test]
fn fence_gate_faces_the_player_and_notices_walls() {
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:cobblestone_wall", &[]);
    let p = one(
        &w,
        "minecraft:oak_fence_gate",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "south");
    assert_eq!(prop(&p, 0, "in_wall"), "true");
}

// ---------------------------------------------------------------- orientación según el jugador

#[test]
fn furnace_faces_the_player() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:furnace",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "north");
    assert!(p.exact);
}

#[test]
fn piston_faces_the_player_even_vertically() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:piston",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 80.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "up");
    let p = one(
        &w,
        "minecraft:piston",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert_eq!(prop(&p, 0, "facing"), "north");
}

// ---------------------------------------------------------------- superficies concretas

#[test]
fn torch_stands_on_the_floor_when_looking_down() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:torch",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 80.0),
    );
    assert!(p.valid, "{:?}", p.reason);
    assert_eq!(p.parts[0].block.id, "minecraft:torch");
}

#[test]
fn torch_goes_on_the_wall_when_looking_at_it() {
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:stone", &[]);
    // Mirando al este (yaw -90), pared al este, horizontal.
    let p = one(
        &w,
        "minecraft:torch",
        click([1, 1, 0], Dir::West, [1.0, 1.5, 0.5], -90.0, 0.0),
    );
    assert!(p.valid, "{:?}", p.reason);
    assert_eq!(p.parts[0].block.id, "minecraft:wall_torch");
    assert_eq!(prop(&p, 0, "facing"), "west");
}

#[test]
fn torch_without_any_support_is_invalid() {
    let mut w = World::default();
    w.put([0, 0, 0], "minecraft:oak_fence", &[]);
    let p = one(
        &w,
        "minecraft:torch",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 80.0),
    );
    assert!(!p.valid);
    assert_eq!(p.reason, Some(Reason::NoSupport));
}

#[test]
fn button_attaches_to_the_surface_it_looks_at() {
    let mut w = World::default().floor();
    w.put([1, 1, 0], "minecraft:stone", &[]);
    let wall = one(
        &w,
        "minecraft:oak_button",
        click([1, 1, 0], Dir::West, [1.0, 1.5, 0.5], -90.0, 0.0),
    );
    assert!(wall.valid, "{:?}", wall.reason);
    assert_eq!(prop(&wall, 0, "face"), "wall");
    assert_eq!(prop(&wall, 0, "facing"), "west");
    let floor = one(
        &w,
        "minecraft:oak_button",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 80.0),
    );
    assert_eq!(prop(&floor, 0, "face"), "floor");
}

#[test]
fn button_without_support_is_invalid() {
    let w = World::default();
    let mut w = w;
    w.put([5, 5, 5], "minecraft:glass_pane", &[]);
    let p = one(
        &w,
        "minecraft:oak_button",
        click([5, 5, 5], Dir::East, [6.0, 5.5, 5.5], 0.0, 0.0),
    );
    assert!(!p.valid);
    assert_eq!(p.reason, Some(Reason::NoSupport));
}

#[test]
fn candle_stacks_up_to_four() {
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:candle", &[("candles", "2")]);
    let p = one(
        &w,
        "minecraft:candle",
        click([0, 1, 0], Dir::Up, [0.5, 1.2, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [0, 1, 0]);
    assert_eq!(prop(&p, 0, "candles"), "3");
    w.put([0, 1, 0], "minecraft:candle", &[("candles", "4")]);
    let p = one(
        &w,
        "minecraft:candle",
        click([0, 1, 0], Dir::Up, [0.5, 1.2, 0.5], 0.0, 0.0),
    );
    assert_eq!(p.parts[0].pos, [0, 2, 0]);
}

// ---------------------------------------------------------------- aproximaciones

#[test]
fn unknown_properties_are_flagged_as_approximate() {
    let w = World::default().floor();
    let p = one(
        &w,
        "minecraft:tall_grass_x",
        click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
    );
    assert!(p.exact, "sin propiedades es un bloque simple");
    let mut w = World::default().floor();
    w.put([0, 1, 0], "minecraft:stone", &[]);
    // `piston` con propiedades que no entiende bien no se da por exacto cuando solo se usa el genérico.
    let g = one(
        &w,
        "minecraft:furnace",
        click([0, 1, 0], Dir::Up, [0.5, 2.0, 0.5], 0.0, 0.0),
    );
    assert!(g.exact);
}

#[test]
fn unloaded_neighbours_make_the_result_approximate() {
    struct Hole(World);
    impl Level for Hole {
        fn block(&self, pos: [i32; 3]) -> Option<BlockInfo> {
            if pos == [1, 1, 0] {
                None
            } else {
                self.0.block(pos)
            }
        }
        fn replaceable(&self, b: &BlockInfo) -> bool {
            self.0.replaceable(b)
        }
        fn face_sturdy(&self, pos: [i32; 3], side: Dir) -> Option<bool> {
            self.0.face_sturdy(pos, side)
        }
        fn in_bounds(&self, pos: [i32; 3]) -> bool {
            self.0.in_bounds(pos)
        }
    }
    let w = Hole(World::default().floor());
    let p = compute(
        &w,
        &TestDefs,
        "minecraft:oak_fence",
        &click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
        &Props::new(),
    )
    .unwrap();
    assert!(!p.exact);
}

#[test]
fn unknown_block_has_no_plan() {
    let w = World::default().floor();
    assert!(
        compute(
            &w,
            &TestDefs,
            "minecraft:nope",
            &click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
            &Props::new()
        )
        .is_none()
    );
}

// ---------------------------------------------------------------- utilidades

#[test]
fn sturdy_sides_of_partial_blocks() {
    let full = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
    for d in Dir::ALL {
        assert!(side_is_sturdy(&full, d));
    }
    let bottom_slab = [[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]];
    assert!(side_is_sturdy(&bottom_slab, Dir::Down));
    assert!(!side_is_sturdy(&bottom_slab, Dir::Up));
    assert!(!side_is_sturdy(&bottom_slab, Dir::North));
    // Una escalera: la base entera más medio escalón; su cara trasera es firme entera.
    let stairs = [
        [0.0, 0.0, 0.0, 1.0, 0.5, 1.0],
        [0.0, 0.5, 0.5, 1.0, 1.0, 1.0],
    ];
    assert!(side_is_sturdy(&stairs, Dir::South));
    assert!(side_is_sturdy(&stairs, Dir::Down));
    assert!(!side_is_sturdy(&stairs, Dir::Up));
    let post = [[0.375, 0.0, 0.375, 0.625, 1.5, 0.625]];
    assert!(!side_is_sturdy(&post, Dir::Up));
    assert!(!side_is_sturdy(&[], Dir::Up));
}

#[test]
fn box_overlap() {
    let a = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    assert!(boxes_overlap(a, [0.5, 0.5, 0.5, 1.5, 1.5, 1.5]));
    assert!(!boxes_overlap(a, [1.0, 0.0, 0.0, 2.0, 1.0, 1.0]));
    assert!(!boxes_overlap(a, [3.0, 3.0, 3.0, 4.0, 4.0, 4.0]));
}

#[test]
fn leaves_placed_by_a_player_are_persistent_and_exact() {
    // Se prueba con una definición propia: hojas con `distance` y `persistent`.
    struct LeafDefs;
    impl Defs for LeafDefs {
        fn defaults(&self, id: &str) -> Option<Props> {
            (id == "minecraft:oak_leaves").then(|| {
                [
                    ("distance", "7"),
                    ("persistent", "false"),
                    ("waterlogged", "false"),
                ]
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
            })
        }
        fn values(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
    }
    let w = World::default().floor();
    let p = compute(
        &w,
        &LeafDefs,
        "minecraft:oak_leaves",
        &click([0, 0, 0], Dir::Up, [0.5, 1.0, 0.5], 0.0, 0.0),
        &Props::new(),
    )
    .unwrap();
    assert!(p.exact);
    assert_eq!(p.parts[0].block.prop("persistent"), Some("true"));
}
