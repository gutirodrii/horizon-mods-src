//! Las reglas de colocación de Minecraft reescritas en Rust puro: dado el bloque en la mano, dónde se
//! hace clic y hacia dónde mira el jugador, devuelve el estado (o los estados, si ocupa varias
//! posiciones) que tendría el bloque, si se puede colocar y si el cálculo es exacto.
//!
//! No usa la API del juego: el mundo se lee por el trait [`Level`] y las propiedades de cada bloque
//! por [`Defs`], de modo que todo se prueba con `cargo test`.
use crate::geom::{Axis, Dir, nearest_looking, ordered_by_nearest, rotation_segment};
use std::collections::BTreeMap;

pub type Props = BTreeMap<String, String>;

/// Un bloque con sus propiedades.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockInfo {
    /// Id con espacio de nombres (`minecraft:oak_stairs`).
    pub id: String,
    pub props: Props,
}

impl BlockInfo {
    pub fn new(id: &str, props: &[(&str, &str)]) -> Self {
        Self {
            id: id.to_owned(),
            props: props
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }
    /// El id sin espacio de nombres.
    pub fn path(&self) -> &str {
        self.id.split_once(':').map_or(self.id.as_str(), |(_, p)| p)
    }
    pub fn prop(&self, name: &str) -> Option<&str> {
        self.props.get(name).map(String::as_str)
    }
    pub fn dir(&self, name: &str) -> Option<Dir> {
        self.prop(name).and_then(Dir::parse)
    }
    pub fn is_air(&self) -> bool {
        matches!(self.path(), "air" | "cave_air" | "void_air")
    }
    fn is_water_source(&self) -> bool {
        self.id == "minecraft:water" && self.prop("level").is_none_or(|l| l == "0")
    }
}

/// Lo que el motor necesita saber del mundo.
pub trait Level {
    /// El bloque en `pos`; `None` si el chunk no está cargado.
    fn block(&self, pos: [i32; 3]) -> Option<BlockInfo>;
    /// `BlockState.canBeReplaced()`: aire, agua, hierba alta, nieve fina...
    fn replaceable(&self, block: &BlockInfo) -> bool;
    /// Si la cara `side` del bloque en `pos` es lo bastante sólida para apoyar algo
    /// (`isFaceSturdy`); `None` si no se sabe.
    fn face_sturdy(&self, pos: [i32; 3], side: Dir) -> Option<bool>;
    /// Si `pos` cae dentro de los límites de altura del mundo.
    fn in_bounds(&self, pos: [i32; 3]) -> bool;
}

/// Lo que el motor necesita saber de la definición de cada bloque.
pub trait Defs {
    /// Las propiedades del estado por defecto del bloque; `None` si el bloque no existe.
    fn defaults(&self, id: &str) -> Option<Props>;
    /// Los valores legales de una propiedad.
    fn values(&self, id: &str, prop: &str) -> Vec<String>;
}

/// El clic del jugador.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    /// Bloque sobre el que se hace clic.
    pub clicked: [i32; 3],
    /// Cara del bloque a la que se apunta.
    pub face: Dir,
    /// Punto exacto del clic, en coordenadas del mundo.
    pub hit: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub sneaking: bool,
}

/// Por qué una colocación no es válida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// La posición está ocupada por algo que no se reemplaza.
    Occupied,
    /// No tiene dónde apoyarse.
    NoSupport,
    /// Falta el espacio de la segunda mitad (puertas, camas, plantas altas).
    NoRoom,
    /// Fuera de los límites del mundo.
    OutOfWorld,
    /// El jugador estorba.
    PlayerInWay,
}

/// Una de las posiciones que ocupa el bloque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub pos: [i32; 3],
    pub block: BlockInfo,
}

/// Una propiedad que se puede girar a mano y sus valores, en el orden en que se recorren.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cycle {
    pub name: &'static str,
    pub values: Vec<String>,
}

/// El resultado de calcular la colocación.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub parts: Vec<Part>,
    pub valid: bool,
    pub reason: Option<Reason>,
    /// `false` si el cálculo es una aproximación (bloque desconocido o vecinos que no se pueden leer).
    pub exact: bool,
    /// El bloque tiene colisión, así que un jugador dentro de su posición impide colocarlo.
    pub solid: bool,
    /// Lo que se gira con la tecla de rotar y con la de voltear.
    pub primary: Option<Cycle>,
    pub secondary: Option<Cycle>,
}

pub fn off(pos: [i32; 3], d: Dir) -> [i32; 3] {
    d.offset(pos)
}

const HORIZONTALS: [&str; 4] = ["north", "east", "south", "west"];
const SIX: [&str; 6] = ["north", "east", "south", "west", "up", "down"];

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// Familia de colocación de un bloque: decide qué regla se le aplica.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Family {
    Plain,
    Slab,
    Stairs,
    Axis,
    Fence,
    Pane,
    Wall,
    Door,
    Trapdoor,
    FenceGate,
    Bed,
    TallPlant,
    /// Antorcha, cartel, estandarte o cabeza: de pie en el suelo o en la pared (`id` de la versión de pared).
    FloorOrWall(String),
    /// Botón, palanca: `face` y `facing`.
    FaceAttached,
    /// Escalera de mano: pegada a una pared.
    Ladder,
    Lantern,
    /// `facing` hacia la cara clicada y con apoyo detrás (amatista).
    Cluster,
    Stackable(&'static str, u32),
    Facing(FacingRule),
    /// Solo necesita suelo firme debajo.
    FloorOnly,
    /// Desconocido: estado por defecto y se avisa de que es aproximado.
    Generic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FacingRule {
    /// Mira hacia el jugador (hornos, cofres, calabazas...).
    OppositeHorizontal,
    /// Mira hacia donde mira el jugador (campamentos).
    SameHorizontal,
    /// Girada 90° a la derecha de la mirada (yunques).
    Clockwise,
    /// En la dirección opuesta a la que mira el jugador, incluida la vertical (pistones, dispensadores).
    NearestOpposite,
    /// En la cara clicada (barra del End, pararrayos, shulker).
    ClickedFace,
    /// Tolva.
    Hopper,
}

const OPPOSITE_HORIZONTAL: &[&str] = &[
    "furnace",
    "blast_furnace",
    "smoker",
    "carved_pumpkin",
    "jack_o_lantern",
    "loom",
    "stonecutter",
    "lectern",
    "ender_chest",
    "chest",
    "trapped_chest",
    "repeater",
    "comparator",
    "beehive",
    "bee_nest",
    "end_portal_frame",
];

const NEAREST_OPPOSITE: &[&str] = &[
    "dispenser",
    "dropper",
    "piston",
    "sticky_piston",
    "barrel",
    "command_block",
    "chain_command_block",
    "repeating_command_block",
];

fn floor_or_wall(path: &str, defs: &dyn Defs, ns: &str) -> Option<String> {
    let wall = if path == "torch" || path.ends_with("_torch") {
        path.strip_suffix("torch")
            .map(|stem| format!("{stem}wall_torch"))
    } else if path.ends_with("_hanging_sign") {
        None
    } else if let Some(stem) = path.strip_suffix("_sign") {
        Some(format!("{stem}_wall_sign"))
    } else if let Some(stem) = path.strip_suffix("_banner") {
        Some(format!("{stem}_wall_banner"))
    } else if let Some(stem) = path.strip_suffix("_head") {
        Some(format!("{stem}_wall_head"))
    } else {
        path.strip_suffix("_skull")
            .map(|stem| format!("{stem}_wall_skull"))
    }?;
    let id = format!("{ns}:{wall}");
    defs.defaults(&id).map(|_| id)
}

fn family_of(item: &BlockInfo, defs: &dyn Defs) -> Family {
    let path = item.path();
    let ns = item.id.split_once(':').map_or("minecraft", |(n, _)| n);
    let has = |p: &str| item.props.contains_key(p);
    if let Some(wall) = floor_or_wall(path, defs, ns) {
        return Family::FloorOrWall(wall);
    }
    if path.ends_with("_door") && has("hinge") && has("half") {
        return Family::Door;
    }
    if path.ends_with("_trapdoor") && has("half") {
        return Family::Trapdoor;
    }
    if path.ends_with("_fence_gate") && has("facing") {
        return Family::FenceGate;
    }
    if path.ends_with("_fence") && has("north") {
        return Family::Fence;
    }
    if (path.ends_with("_pane") || path.ends_with("_bars")) && has("north") {
        return Family::Pane;
    }
    if path.ends_with("_wall") && has("up") {
        return Family::Wall;
    }
    if path.ends_with("_stairs") && has("shape") {
        return Family::Stairs;
    }
    if path.ends_with("_slab") && has("type") {
        return Family::Slab;
    }
    if path.ends_with("_bed") && has("part") {
        return Family::Bed;
    }
    if has("half") && matches!(item.prop("half"), Some("lower")) && !has("hinge") {
        return Family::TallPlant;
    }
    if has("candles") {
        return Family::Stackable("candles", 4);
    }
    if has("pickles") {
        return Family::Stackable("pickles", 4);
    }
    if has("eggs") {
        return Family::Stackable("eggs", 4);
    }
    if path == "snow" && has("layers") {
        return Family::Stackable("layers", 8);
    }
    if has("face") && has("facing") {
        return Family::FaceAttached;
    }
    if path == "ladder" {
        return Family::Ladder;
    }
    if path.ends_with("lantern") && has("hanging") {
        return Family::Lantern;
    }
    if path.ends_with("amethyst_cluster") || path.ends_with("_amethyst_bud") {
        return Family::Cluster;
    }
    if has("axis") && defs.values(&item.id, "axis").len() == 3 {
        return Family::Axis;
    }
    if path == "end_rod" || path == "lightning_rod" || path.ends_with("shulker_box") {
        return Family::Facing(FacingRule::ClickedFace);
    }
    if path == "hopper" {
        return Family::Facing(FacingRule::Hopper);
    }
    if path.ends_with("anvil") && has("facing") {
        return Family::Facing(FacingRule::Clockwise);
    }
    if (path == "campfire" || path == "soul_campfire") && has("facing") {
        return Family::Facing(FacingRule::SameHorizontal);
    }
    if has("facing") && (OPPOSITE_HORIZONTAL.contains(&path) || path.ends_with("glazed_terracotta"))
    {
        return Family::Facing(FacingRule::OppositeHorizontal);
    }
    if has("facing") && NEAREST_OPPOSITE.contains(&path) {
        return Family::Facing(FacingRule::NearestOpposite);
    }
    if path.ends_with("_pressure_plate")
        || path.ends_with("_carpet")
        || path.ends_with("rail")
        || path == "redstone_wire"
    {
        return Family::FloorOnly;
    }
    let leaves = path.ends_with("_leaves");
    if item.props.keys().all(|k| {
        matches!(k.as_str(), "waterlogged" | "snowy")
            || (leaves && matches!(k.as_str(), "distance" | "persistent"))
    }) {
        return Family::Plain;
    }
    Family::Generic
}

/// Todo lo que las reglas necesitan de una colocación en curso.
struct Ctx<'a> {
    level: &'a dyn Level,
    defs: &'a dyn Defs,
    item: &'a BlockInfo,
    click: &'a Click,
    /// Dónde irá el bloque.
    pos: [i32; 3],
    /// Se reemplaza el propio bloque clicado (hierba alta, losa...).
    replaced_clicked: bool,
    ov: &'a Props,
    exact: bool,
    reason: Option<Reason>,
}

impl<'a> Ctx<'a> {
    fn horizontal(&self) -> Dir {
        Dir::from_yaw(self.click.yaw)
    }

    fn block_at(&mut self, pos: [i32; 3]) -> Option<BlockInfo> {
        let b = self.level.block(pos);
        if b.is_none() {
            self.exact = false;
        }
        b
    }

    /// Antes de aplicar una regla que depende de un vecino sin cargar: se asume aire.
    fn block_or_air(&mut self, pos: [i32; 3]) -> BlockInfo {
        self.block_at(pos)
            .unwrap_or_else(|| BlockInfo::new("minecraft:air", &[]))
    }

    fn sturdy(&mut self, pos: [i32; 3], side: Dir) -> bool {
        match self.level.face_sturdy(pos, side) {
            Some(b) => b,
            None => {
                self.exact = false;
                false
            }
        }
    }

    fn fail(&mut self, reason: Reason) {
        self.reason.get_or_insert(reason);
    }

    fn state(&self) -> Props {
        self.defs.defaults(&self.item.id).unwrap_or_default()
    }

    fn set(&self, props: &mut Props, name: &str, value: impl Into<String>) {
        if props.contains_key(name) {
            props.insert(name.to_owned(), value.into());
        }
    }

    /// Aplica a mano lo que el jugador haya fijado, sin salirse de los valores legales.
    fn apply_overrides(&self, props: &mut Props, id: &str, names: &[&str]) {
        for name in names {
            if let Some(v) = self.ov.get(*name)
                && props.contains_key(*name)
                && self.defs.values(id, name).iter().any(|x| x == v)
            {
                props.insert((*name).to_owned(), v.clone());
            }
        }
    }

    fn manual(&self, name: &str) -> bool {
        self.ov.contains_key(name)
    }

    fn waterlogged(&mut self, props: &mut Props) {
        if props.contains_key("waterlogged") {
            let at = self.block_at(self.pos);
            let water = at.is_some_and(|b| b.is_water_source());
            props.insert("waterlogged".to_owned(), water.to_string());
        }
    }

    fn click_y_in_block(&self) -> f64 {
        self.click.hit[1] - f64::from(self.pos[1])
    }

    fn part(&self, pos: [i32; 3], id: &str, props: Props) -> Part {
        Part {
            pos,
            block: BlockInfo {
                id: id.to_owned(),
                props,
            },
        }
    }
}

/// Si `target` se reemplaza al colocar `item` encima (`BlockState.canBeReplaced(BlockPlaceContext)`).
fn can_be_replaced_by(
    level: &dyn Level,
    target: &BlockInfo,
    item: &str,
    click: &Click,
    replacing_clicked: bool,
) -> bool {
    let path = target.path();
    if target.id == item {
        if path.ends_with("_slab")
            && let Some(kind) = target.prop("type")
            && kind != "double"
        {
            if !replacing_clicked {
                return true;
            }
            let upper_half = click.hit[1] - f64::from(click.clicked[1]) > 0.5;
            return if kind == "bottom" {
                click.face == Dir::Up || (upper_half && click.face.is_horizontal())
            } else {
                click.face == Dir::Down || (!upper_half && click.face.is_horizontal())
            };
        }
        for (name, max) in [("candles", 4), ("pickles", 4), ("eggs", 4)] {
            if let Some(n) = target.prop(name).and_then(|v| v.parse::<u32>().ok()) {
                return !click.sneaking && n < max;
            }
        }
        if path == "snow"
            && let Some(n) = target.prop("layers").and_then(|v| v.parse::<u32>().ok())
            && n < 8
        {
            return if replacing_clicked {
                click.face == Dir::Up
            } else {
                true
            };
        }
    }
    level.replaceable(target)
}

/// Calcula cómo se colocaría `item_block` con ese clic. `None` si no hay nada que calcular (bloque
/// desconocido o clic en un bloque sin cargar). `ov` son las propiedades que el jugador fijó a mano.
pub fn compute(
    level: &dyn Level,
    defs: &dyn Defs,
    item_block: &str,
    click: &Click,
    ov: &Props,
) -> Option<Plan> {
    let defaults = defs.defaults(item_block)?;
    let item = BlockInfo {
        id: item_block.to_owned(),
        props: defaults,
    };
    let clicked = level.block(click.clicked)?;
    let replaced_clicked = can_be_replaced_by(level, &clicked, item_block, click, true);
    let pos = if replaced_clicked {
        click.clicked
    } else {
        click.face.offset(click.clicked)
    };
    let target = level.block(pos);
    let mut cx = Ctx {
        level,
        defs,
        item: &item,
        click,
        pos,
        replaced_clicked,
        ov,
        exact: true,
        reason: None,
    };
    match &target {
        Some(t) if can_be_replaced_by(level, t, item_block, click, replaced_clicked) => {}
        Some(_) => cx.fail(Reason::Occupied),
        None => cx.exact = false,
    }
    if !level.in_bounds(pos) {
        cx.fail(Reason::OutOfWorld);
    }
    let family = family_of(&item, defs);
    let mut plan = build(&mut cx, &family);
    plan.valid = cx.reason.is_none();
    plan.reason = cx.reason;
    plan.exact = cx.exact && !matches!(family, Family::Generic);
    Some(plan)
}

fn build(cx: &mut Ctx, family: &Family) -> Plan {
    let id = cx.item.id.clone();
    let mut plan = Plan {
        parts: Vec::new(),
        valid: true,
        reason: None,
        exact: true,
        solid: true,
        primary: None,
        secondary: None,
    };
    let pos = cx.pos;
    let mut props = cx.state();
    match family {
        Family::Plain => {
            if props.contains_key("snowy") {
                let above = cx.block_or_air(off(pos, Dir::Up));
                let snowy = matches!(above.path(), "snow" | "snow_block" | "powder_snow");
                cx.set(&mut props, "snowy", snowy.to_string());
            }
            // Las hojas puestas por un jugador no se caen solas.
            cx.set(&mut props, "persistent", "true");
            cx.waterlogged(&mut props);
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Generic => {
            plan.solid = false;
            // Lo mejor que se puede hacer: el estado por defecto, mirando hacia el jugador si tiene `facing`.
            match cx
                .item
                .props
                .get("facing")
                .map(|_| defs_facing_values(cx.defs, &id))
            {
                Some(values) if values.len() == 4 => {
                    cx.set(&mut props, "facing", cx.horizontal().opposite().name());
                    plan.primary = Some(Cycle {
                        name: "facing",
                        values,
                    });
                }
                Some(values) if values.len() == 6 => {
                    cx.set(
                        &mut props,
                        "facing",
                        nearest_looking(cx.click.yaw, cx.click.pitch)
                            .opposite()
                            .name(),
                    );
                    plan.primary = Some(Cycle {
                        name: "facing",
                        values,
                    });
                }
                _ => {}
            }
            cx.apply_overrides(&mut props, &id, &["facing"]);
            cx.waterlogged(&mut props);
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Slab => {
            let upper = cx.click_y_in_block() > 0.5;
            let target = cx.block_at(pos);
            let double = target.as_ref().is_some_and(|t| {
                t.id == id
                    && t.prop("type").is_some_and(|k| k != "double")
                    && can_be_replaced_by(cx.level, t, &id, cx.click, cx.replaced_clicked)
            });
            if double {
                cx.set(&mut props, "type", "double");
                cx.set(&mut props, "waterlogged", "false");
            } else {
                let kind = if cx.click.face != Dir::Down && (cx.click.face == Dir::Up || !upper) {
                    "bottom"
                } else {
                    "top"
                };
                cx.set(&mut props, "type", kind);
                cx.apply_overrides(&mut props, &id, &["type"]);
                cx.waterlogged(&mut props);
            }
            plan.primary = Some(Cycle {
                name: "type",
                values: strings(&["bottom", "top"]),
            });
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Stairs => {
            let facing = cx.horizontal();
            let bottom = cx.click.face != Dir::Down
                && (cx.click.face == Dir::Up || cx.click_y_in_block() <= 0.5);
            cx.set(&mut props, "facing", facing.name());
            cx.set(&mut props, "half", if bottom { "bottom" } else { "top" });
            cx.apply_overrides(&mut props, &id, &["facing", "half"]);
            let shape = stairs_shape(cx, &props);
            cx.set(&mut props, "shape", shape);
            cx.waterlogged(&mut props);
            plan.primary = Some(Cycle {
                name: "facing",
                values: strings(&HORIZONTALS),
            });
            plan.secondary = Some(Cycle {
                name: "half",
                values: strings(&["bottom", "top"]),
            });
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Axis => {
            cx.set(&mut props, "axis", axis_name(cx.click.face.axis()));
            cx.apply_overrides(&mut props, &id, &["axis"]);
            cx.waterlogged(&mut props);
            plan.primary = Some(Cycle {
                name: "axis",
                values: strings(&["y", "x", "z"]),
            });
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Fence | Family::Pane | Family::Wall => {
            connections(cx, family, &mut props);
            cx.waterlogged(&mut props);
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Door => door(cx, &mut plan, props),
        Family::Trapdoor => {
            let (facing, half) = if !cx.replaced_clicked && cx.click.face.is_horizontal() {
                (
                    cx.click.face,
                    if cx.click_y_in_block() > 0.5 {
                        "top"
                    } else {
                        "bottom"
                    },
                )
            } else {
                (
                    cx.horizontal().opposite(),
                    if cx.click.face == Dir::Up {
                        "bottom"
                    } else {
                        "top"
                    },
                )
            };
            cx.set(&mut props, "facing", facing.name());
            cx.set(&mut props, "half", half);
            cx.apply_overrides(&mut props, &id, &["facing", "half"]);
            cx.waterlogged(&mut props);
            plan.primary = Some(Cycle {
                name: "facing",
                values: strings(&HORIZONTALS),
            });
            plan.secondary = Some(Cycle {
                name: "half",
                values: strings(&["bottom", "top"]),
            });
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::FenceGate => {
            let facing = cx.horizontal();
            cx.set(&mut props, "facing", facing.name());
            cx.apply_overrides(&mut props, &id, &["facing"]);
            let facing = props
                .get("facing")
                .and_then(|f| Dir::parse(f))
                .unwrap_or(facing);
            let mut in_wall = false;
            for side in [facing.cw(), facing.ccw()] {
                let n = cx.block_or_air(off(pos, side));
                in_wall |= n.path().ends_with("_wall") && n.props.contains_key("up");
            }
            cx.set(&mut props, "in_wall", in_wall.to_string());
            plan.primary = Some(Cycle {
                name: "facing",
                values: strings(&HORIZONTALS),
            });
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Bed => {
            let facing = cx.horizontal();
            cx.set(&mut props, "facing", facing.name());
            cx.apply_overrides(&mut props, &id, &["facing"]);
            let facing = props
                .get("facing")
                .and_then(|f| Dir::parse(f))
                .unwrap_or(facing);
            let head_pos = off(pos, facing);
            let head_block = cx.block_at(head_pos);
            if !head_block.is_some_and(|b| cx.level.replaceable(&b)) {
                cx.fail(Reason::NoRoom);
            }
            if !cx.level.in_bounds(head_pos) {
                cx.fail(Reason::OutOfWorld);
            }
            let mut head = props.clone();
            cx.set(&mut head, "part", "head");
            plan.primary = Some(Cycle {
                name: "facing",
                values: strings(&HORIZONTALS),
            });
            plan.parts.push(cx.part(pos, &id, props));
            plan.parts.push(cx.part(head_pos, &id, head));
        }
        Family::TallPlant => {
            cx.set(&mut props, "half", "lower");
            let above = off(pos, Dir::Up);
            let room = cx.block_at(above).is_some_and(|b| cx.level.replaceable(&b));
            if !room {
                cx.fail(Reason::NoRoom);
            }
            if !cx.level.in_bounds(above) {
                cx.fail(Reason::OutOfWorld);
            }
            // Las plantas piden un suelo concreto (tierra, hierba...) que no se puede comprobar aquí.
            cx.exact = false;
            plan.solid = false;
            let mut upper = props.clone();
            cx.set(&mut upper, "half", "upper");
            plan.parts.push(cx.part(pos, &id, props));
            plan.parts.push(cx.part(above, &id, upper));
        }
        Family::FloorOrWall(wall_id) => floor_or_wall_block(cx, &mut plan, props, wall_id),
        Family::FaceAttached => face_attached(cx, &mut plan, props),
        Family::Ladder => {
            plan.solid = false;
            wall_attached(cx, &mut plan, props, &id);
        }
        Family::Lantern => {
            plan.solid = false;
            let mut chosen = None;
            for d in ordered_by_nearest(cx.click.yaw, cx.click.pitch) {
                if d.axis() != Axis::Y {
                    continue;
                }
                let hanging = d == Dir::Up;
                let support = if hanging {
                    off(pos, Dir::Up)
                } else {
                    off(pos, Dir::Down)
                };
                let side = if hanging { Dir::Down } else { Dir::Up };
                if cx.sturdy(support, side) {
                    chosen = Some(hanging);
                    break;
                }
            }
            match chosen {
                Some(h) => cx.set(&mut props, "hanging", h.to_string()),
                None => {
                    cx.fail(Reason::NoSupport);
                    cx.set(&mut props, "hanging", "false");
                }
            }
            cx.waterlogged(&mut props);
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Cluster => {
            plan.solid = false;
            let facing = cx.click.face;
            cx.set(&mut props, "facing", facing.name());
            if !cx.sturdy(off(pos, facing.opposite()), facing) {
                cx.fail(Reason::NoSupport);
            }
            cx.waterlogged(&mut props);
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Stackable(name, max) => {
            let current = cx
                .block_at(pos)
                .filter(|b| b.id == id)
                .and_then(|b| b.prop(name).and_then(|v| v.parse::<u32>().ok()));
            let count = current.map_or(1, |n| (n + 1).min(*max));
            cx.set(&mut props, name, count.to_string());
            cx.waterlogged(&mut props);
            plan.solid = false;
            if current.is_none() && *name != "layers" && !cx.sturdy(off(pos, Dir::Down), Dir::Up) {
                cx.fail(Reason::NoSupport);
            }
            plan.parts.push(cx.part(pos, &id, props));
        }
        Family::Facing(rule) => facing_block(cx, &mut plan, props, *rule),
        Family::FloorOnly => {
            plan.solid = false;
            if !cx.sturdy(off(pos, Dir::Down), Dir::Up) {
                cx.fail(Reason::NoSupport);
            }
            // Los raíles y el polvo de redstone cambian de forma según los vecinos.
            if props.contains_key("shape") || props.contains_key("north") {
                cx.exact = false;
            }
            cx.waterlogged(&mut props);
            plan.parts.push(cx.part(pos, &id, props));
        }
    }
    plan
}

fn defs_facing_values(defs: &dyn Defs, id: &str) -> Vec<String> {
    let values = defs.values(id, "facing");
    // Orden de giro de las horizontales; las seis direcciones al final.
    let mut ordered: Vec<String> = SIX
        .iter()
        .filter(|s| values.iter().any(|v| v == *s))
        .map(|s| (*s).to_owned())
        .collect();
    for v in values {
        if !ordered.contains(&v) {
            ordered.push(v);
        }
    }
    ordered
}

fn axis_name(axis: Axis) -> &'static str {
    match axis {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    }
}

fn is_stairs(b: &BlockInfo) -> bool {
    b.path().ends_with("_stairs") && b.props.contains_key("half") && b.props.contains_key("facing")
}

/// Forma de una escalera según sus vecinas (`StairBlock.getStairsShape`).
fn stairs_shape(cx: &mut Ctx, props: &Props) -> &'static str {
    let facing = props
        .get("facing")
        .and_then(|f| Dir::parse(f))
        .unwrap_or(Dir::North);
    let half = props.get("half").cloned().unwrap_or_default();
    let pos = cx.pos;
    let front = cx.block_or_air(off(pos, facing));
    let can_take = |cx: &mut Ctx, dir: Dir| -> bool {
        let b = cx.block_or_air(off(pos, dir));
        !is_stairs(&b) || b.dir("facing") != Some(facing) || b.prop("half") != Some(half.as_str())
    };
    if is_stairs(&front) && front.prop("half") == Some(half.as_str()) {
        let d = front.dir("facing").unwrap_or(facing);
        if d.axis() != facing.axis() && can_take(cx, d.opposite()) {
            return if d == facing.ccw() {
                "outer_left"
            } else {
                "outer_right"
            };
        }
    }
    let back = cx.block_or_air(off(pos, facing.opposite()));
    if is_stairs(&back) && back.prop("half") == Some(half.as_str()) {
        let d = back.dir("facing").unwrap_or(facing);
        if d.axis() != facing.axis() && can_take(cx, d) {
            return if d == facing.ccw() {
                "inner_left"
            } else {
                "inner_right"
            };
        }
    }
    "straight"
}

/// Bloques que no se pueden conectar a vallas, muros y paneles aunque sean sólidos.
fn connection_exception(b: &BlockInfo) -> bool {
    let p = b.path();
    p.ends_with("_leaves")
        || matches!(
            p,
            "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin"
        )
        || p.ends_with("shulker_box")
}

fn gate_connects(gate: &BlockInfo, towards: Dir) -> bool {
    gate.dir("facing")
        .is_some_and(|f| f.axis() == towards.cw().axis())
}

fn connections(cx: &mut Ctx, family: &Family, props: &mut Props) {
    let pos = cx.pos;
    let item_path = cx.item.path().to_owned();
    let wooden = !item_path.contains("nether_brick");
    let mut sides: Vec<(Dir, bool)> = Vec::new();
    for d in Dir::HORIZONTAL {
        let npos = off(pos, d);
        let Some(n) = cx.block_at(npos) else {
            sides.push((d, false));
            continue;
        };
        let np = n.path();
        let is_gate = np.ends_with("_fence_gate");
        let connects_gate = is_gate && gate_connects(&n, d);
        let is_wall = np.ends_with("_wall") && n.props.contains_key("up");
        let is_pane = np.ends_with("_pane") || np.ends_with("_bars");
        let is_fence = np.ends_with("_fence") && n.props.contains_key("north");
        let exception = connection_exception(&n);
        let sturdy = if exception || n.is_air() {
            false
        } else {
            cx.sturdy(npos, d.opposite())
        };
        let connected = match family {
            Family::Fence => {
                (is_fence && (!np.contains("nether_brick") == wooden))
                    || connects_gate
                    || (!exception && sturdy)
            }
            Family::Pane => is_pane || is_wall || (!exception && sturdy),
            _ => is_wall || connects_gate || is_pane || (!exception && sturdy),
        };
        sides.push((d, connected));
    }
    match family {
        Family::Wall => {
            let above_pos = off(pos, Dir::Up);
            let above = cx.block_or_air(above_pos);
            let above_air = above.is_air() || cx.level.replaceable(&above);
            let covered = !above_air && cx.sturdy(above_pos, Dir::Down);
            if !above_air && !covered {
                cx.exact = false;
            }
            let mut heights = BTreeMap::new();
            for (d, connected) in &sides {
                let h = if !connected {
                    "none"
                } else if covered {
                    "tall"
                } else {
                    "low"
                };
                heights.insert(*d, h);
                props.insert(d.name().to_owned(), h.to_owned());
            }
            let none = |d: Dir| heights[&d] == "none";
            let (n, e, s, w) = (
                none(Dir::North),
                none(Dir::East),
                none(Dir::South),
                none(Dir::West),
            );
            let not_straight = (n && e && s && w) || n != s || e != w;
            let up = if above.path().ends_with("_wall") && above.prop("up") == Some("true")
                || not_straight
            {
                true
            } else if (heights[&Dir::North] == "tall" && heights[&Dir::South] == "tall")
                || (heights[&Dir::East] == "tall" && heights[&Dir::West] == "tall")
            {
                false
            } else {
                covered || matches!(above.path(), "torch" | "redstone_torch" | "soul_torch")
            };
            props.insert("up".to_owned(), up.to_string());
        }
        _ => {
            for (d, connected) in sides {
                props.insert(d.name().to_owned(), connected.to_string());
            }
        }
    }
}

fn door(cx: &mut Ctx, plan: &mut Plan, mut props: Props) {
    let id = cx.item.id.clone();
    let pos = cx.pos;
    let above = off(pos, Dir::Up);
    let mut facing = cx.horizontal();
    cx.set(&mut props, "facing", facing.name());
    cx.apply_overrides(&mut props, &id, &["facing"]);
    facing = props
        .get("facing")
        .and_then(|f| Dir::parse(f))
        .unwrap_or(facing);
    let hinge = door_hinge(cx, facing);
    cx.set(&mut props, "half", "lower");
    cx.set(&mut props, "hinge", hinge);
    cx.apply_overrides(&mut props, &id, &["hinge"]);
    let room = cx.block_at(above).is_some_and(|b| cx.level.replaceable(&b));
    if !room {
        cx.fail(Reason::NoRoom);
    }
    if !cx.level.in_bounds(above) {
        cx.fail(Reason::OutOfWorld);
    }
    if !cx.sturdy(off(pos, Dir::Down), Dir::Up) {
        cx.fail(Reason::NoSupport);
    }
    let mut upper = props.clone();
    cx.set(&mut upper, "half", "upper");
    plan.primary = Some(Cycle {
        name: "facing",
        values: strings(&HORIZONTALS),
    });
    plan.secondary = Some(Cycle {
        name: "hinge",
        values: strings(&["left", "right"]),
    });
    plan.parts.push(cx.part(pos, &id, props));
    plan.parts.push(cx.part(above, &id, upper));
}

/// Lado de las bisagras (`DoorBlock.getHinge`).
fn door_hinge(cx: &mut Ctx, facing: Dir) -> &'static str {
    let pos = cx.pos;
    let above = off(pos, Dir::Up);
    let ccw = facing.ccw();
    let cw = facing.cw();
    let full = |cx: &mut Ctx, p: [i32; 3]| -> i32 {
        // `isCollisionShapeFullBlock`: se aproxima con que sus seis caras sean firmes.
        let b = cx.block_or_air(p);
        if b.is_air() {
            return 0;
        }
        i32::from(
            Dir::ALL
                .iter()
                .all(|s| cx.level.face_sturdy(p, *s) == Some(true)),
        )
    };
    let (p_ccw, p_cw) = (off(pos, ccw), off(pos, cw));
    let left_solid = full(cx, p_ccw) + full(cx, off(above, ccw));
    let right_solid = full(cx, p_cw) + full(cx, off(above, cw));
    let door_at = |cx: &mut Ctx, p: [i32; 3]| {
        let b = cx.block_or_air(p);
        b.id == cx.item.id && b.prop("half") == Some("lower")
    };
    let left_door = door_at(cx, p_ccw);
    let right_door = door_at(cx, p_cw);
    let i = right_solid - left_solid;
    if (!left_door || right_door) && i <= 0 {
        if (!right_door || left_door) && i >= 0 {
            let [sx, _, sz] = facing.normal();
            let dx = cx.click.hit[0] - f64::from(pos[0]);
            let dz = cx.click.hit[2] - f64::from(pos[2]);
            let right = !((sx >= 0 || dz >= 0.5)
                && (sx <= 0 || dz <= 0.5)
                && (sz >= 0 || dx <= 0.5)
                && (sz <= 0 || dx >= 0.5));
            if right { "right" } else { "left" }
        } else {
            "left"
        }
    } else {
        "right"
    }
}

fn facing_block(cx: &mut Ctx, plan: &mut Plan, mut props: Props, rule: FacingRule) {
    let id = cx.item.id.clone();
    let pos = cx.pos;
    let click = *cx.click;
    let facing = match rule {
        FacingRule::OppositeHorizontal => cx.horizontal().opposite(),
        FacingRule::SameHorizontal => cx.horizontal(),
        FacingRule::Clockwise => cx.horizontal().cw(),
        FacingRule::NearestOpposite => nearest_looking(click.yaw, click.pitch).opposite(),
        FacingRule::ClickedFace => {
            let behind = cx.block_or_air(off(pos, click.face.opposite()));
            if cx.item.path() == "end_rod"
                && behind.id == id
                && behind.dir("facing") == Some(click.face)
            {
                click.face.opposite()
            } else {
                click.face
            }
        }
        FacingRule::Hopper => {
            let d = click.face.opposite();
            if d.axis() == Axis::Y { Dir::Down } else { d }
        }
    };
    cx.set(&mut props, "facing", facing.name());
    cx.apply_overrides(&mut props, &id, &["facing"]);
    cx.waterlogged(&mut props);
    // Los cofres se unen al vecino: solo se sabe si es uno solo.
    if cx.item.path().ends_with("chest") && props.contains_key("type") {
        let f = props
            .get("facing")
            .and_then(|f| Dir::parse(f))
            .unwrap_or(facing);
        for side in [f.cw(), f.ccw()] {
            let n = cx.block_or_air(off(pos, side));
            if n.id == id && n.prop("type") == Some("single") && n.dir("facing") == Some(f) {
                cx.exact = false;
            }
        }
    }
    let six = rule == FacingRule::NearestOpposite || rule == FacingRule::ClickedFace;
    let values = if rule == FacingRule::Hopper {
        strings(&["north", "east", "south", "west", "down"])
    } else if six {
        strings(&SIX)
    } else {
        strings(&HORIZONTALS)
    };
    plan.primary = Some(Cycle {
        name: "facing",
        values,
    });
    plan.solid = !matches!(rule, FacingRule::ClickedFace);
    plan.parts.push(cx.part(pos, &id, props));
}

/// Antorchas, carteles, estandartes y cabezas (`StandingAndWallBlockItem.getPlacementState`).
fn floor_or_wall_block(cx: &mut Ctx, plan: &mut Plan, props: Props, wall_id: &str) {
    plan.solid = false;
    let id = cx.item.id.clone();
    let pos = cx.pos;
    let path = cx.item.path().to_owned();
    // Cartel, estandarte o cabeza de pie giran en 16 pasos; la antorcha no gira.
    let rotates = props.contains_key("rotation");
    for d in ordered_by_nearest(cx.click.yaw, cx.click.pitch) {
        if d == Dir::Down {
            continue;
        }
        if d == Dir::Up {
            // De pie en el suelo.
            let mut p = props.clone();
            if rotates {
                cx.set(
                    &mut p,
                    "rotation",
                    rotation_segment(cx.click.yaw).to_string(),
                );
                cx.apply_overrides(&mut p, &id, &["rotation"]);
                plan.primary = Some(Cycle {
                    name: "rotation",
                    values: (0..16).map(|n| n.to_string()).collect(),
                });
            }
            cx.waterlogged(&mut p);
            let supported = if path.ends_with("torch") {
                cx.sturdy(off(pos, Dir::Down), Dir::Up)
            } else {
                !cx.block_or_air(off(pos, Dir::Down)).is_air()
            };
            if supported {
                plan.parts.push(cx.part(pos, &id, p));
                return;
            }
        } else if d.is_horizontal() {
            let facing = d.opposite();
            if cx.sturdy(off(pos, d), facing) {
                let mut p = cx.defs.defaults(wall_id).unwrap_or_default();
                if p.contains_key("facing") {
                    p.insert("facing".to_owned(), facing.name().to_owned());
                }
                cx.waterlogged(&mut p);
                plan.parts.push(cx.part(pos, wall_id, p));
                return;
            }
        }
    }
    cx.fail(Reason::NoSupport);
    let mut p = props;
    cx.waterlogged(&mut p);
    plan.parts.push(cx.part(pos, &id, p));
}

/// Escaleras de mano y similares: pegadas a una pared que las sostenga.
fn wall_attached(cx: &mut Ctx, plan: &mut Plan, mut props: Props, id: &str) {
    let pos = cx.pos;
    for d in ordered_by_nearest(cx.click.yaw, cx.click.pitch) {
        if !d.is_horizontal() {
            continue;
        }
        let facing = d.opposite();
        if cx.sturdy(off(pos, d), facing) {
            cx.set(&mut props, "facing", facing.name());
            cx.waterlogged(&mut props);
            plan.parts.push(cx.part(pos, id, props));
            return;
        }
    }
    cx.fail(Reason::NoSupport);
    cx.set(&mut props, "facing", cx.horizontal().opposite().name());
    cx.waterlogged(&mut props);
    plan.parts.push(cx.part(pos, id, props));
}

/// Botones y palancas (`FaceAttachedHorizontalDirectionalBlock.getStateForPlacement`).
fn face_attached(cx: &mut Ctx, plan: &mut Plan, mut props: Props) {
    plan.solid = false;
    let id = cx.item.id.clone();
    let pos = cx.pos;
    plan.primary = Some(Cycle {
        name: "facing",
        values: strings(&HORIZONTALS),
    });
    plan.secondary = Some(Cycle {
        name: "face",
        values: strings(&["floor", "wall", "ceiling"]),
    });
    let manual = cx.manual("facing") || cx.manual("face");
    let attached_ok = |cx: &mut Ctx, p: &Props| -> bool {
        let face = p.get("face").map(String::as_str).unwrap_or("wall");
        let facing = p
            .get("facing")
            .and_then(|f| Dir::parse(f))
            .unwrap_or(Dir::North);
        let connected = match face {
            "ceiling" => Dir::Down,
            "floor" => Dir::Up,
            _ => facing,
        };
        cx.sturdy(off(pos, connected.opposite()), connected)
    };
    if manual {
        let mut p = props.clone();
        let d = nearest_looking(cx.click.yaw, cx.click.pitch);
        if d.axis() == Axis::Y {
            cx.set(
                &mut p,
                "face",
                if d == Dir::Up { "ceiling" } else { "floor" },
            );
            cx.set(&mut p, "facing", cx.horizontal().name());
        } else {
            cx.set(&mut p, "face", "wall");
            cx.set(&mut p, "facing", d.opposite().name());
        }
        cx.apply_overrides(&mut p, &id, &["face", "facing"]);
        if !attached_ok(cx, &p) {
            cx.fail(Reason::NoSupport);
        }
        cx.waterlogged(&mut p);
        plan.parts.push(cx.part(pos, &id, p));
        return;
    }
    for d in ordered_by_nearest(cx.click.yaw, cx.click.pitch) {
        let mut p = props.clone();
        if d.axis() == Axis::Y {
            cx.set(
                &mut p,
                "face",
                if d == Dir::Up { "ceiling" } else { "floor" },
            );
            cx.set(&mut p, "facing", cx.horizontal().name());
        } else {
            cx.set(&mut p, "face", "wall");
            cx.set(&mut p, "facing", d.opposite().name());
        }
        if attached_ok(cx, &p) {
            cx.waterlogged(&mut p);
            plan.parts.push(cx.part(pos, &id, p));
            return;
        }
    }
    cx.fail(Reason::NoSupport);
    cx.set(&mut props, "face", "wall");
    cx.set(&mut props, "facing", cx.horizontal().opposite().name());
    plan.parts.push(cx.part(pos, &id, props));
}

/// Solape de dos cajas `[min_x, min_y, min_z, max_x, max_y, max_z]` (con una pizca de margen).
pub fn boxes_overlap(a: [f64; 6], b: [f64; 6]) -> bool {
    const EPS: f64 = 1e-6;
    a[0] < b[3] - EPS
        && a[3] > b[0] + EPS
        && a[1] < b[4] - EPS
        && a[4] > b[1] + EPS
        && a[2] < b[5] - EPS
        && a[5] > b[2] + EPS
}

/// Si las cajas de colisión de un bloque (en coordenadas del bloque, 0 a 1) cubren por entero su
/// cara `side`: lo que hace falta para apoyar algo encima.
pub fn side_is_sturdy(boxes: &[[f64; 6]], side: Dir) -> bool {
    const N: usize = 16;
    let (a, b, plane_axis, high) = match side {
        Dir::Down => (0, 2, 1, false),
        Dir::Up => (0, 2, 1, true),
        Dir::North => (0, 1, 2, false),
        Dir::South => (0, 1, 2, true),
        Dir::West => (2, 1, 0, false),
        Dir::East => (2, 1, 0, true),
    };
    const EPS: f64 = 1e-4;
    let touching: Vec<&[f64; 6]> = boxes
        .iter()
        .filter(|bx| {
            if high {
                bx[plane_axis + 3] >= 1.0 - EPS
            } else {
                bx[plane_axis] <= EPS
            }
        })
        .collect();
    (0..N).all(|i| {
        (0..N).all(|j| {
            let (ca, cb) = ((i as f64 + 0.5) / N as f64, (j as f64 + 0.5) / N as f64);
            touching.iter().any(|bx| {
                ca >= bx[a] - EPS
                    && ca <= bx[a + 3] + EPS
                    && cb >= bx[b] - EPS
                    && cb <= bx[b + 3] + EPS
            })
        })
    })
}

#[cfg(test)]
mod tests;
