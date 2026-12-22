//! Shulker Preview: al pasar el cursor sobre una Shulker Box en cualquier inventario, el tooltip
//! muestra debajo del texto un panel de 9×3 con sus objetos.
//!
//! Todo es cliente y de solo lectura: el contenido sale del componente `minecraft:container` del
//! propio objeto (ver `contents`), así que se actualiza solo cuando cambia y desaparece con el
//! tooltip. Cada una de las 17 cajas lleva una `ItemPart` con los dos ganchos de tooltip:
//! `tooltip_component` reserva el hueco y `tooltip_component_draw` lo dibuja.
mod contents;
mod layout;
mod palette;

use mod_api::{
    ClientHost, DrawContext, GuiDraw, Hooks, ItemPart, ItemStack, Registrar, RegistrationContext, Text,
    TooltipComponentDrawEvent, TooltipComponentEvent,
};
use palette::Shulker;

/// Clave de traducción del mensaje de la Shulker vacía (`assets/shulker_preview/lang`).
const EMPTY_KEY: &str = "shulker_preview.empty";

// Colores ARGB. El panel es más oscuro que el tooltip y las celdas imitan el hueco del inventario
// (borde claro abajo a la derecha, oscuro arriba a la izquierda) pero apagado, para no destacar.
const PANEL_FILL: u32 = 0x66000000;
const CELL_FILL: u32 = 0xB0303030;
const CELL_SHADOW: u32 = 0xFF121212;
const CELL_LIGHT: u32 = 0xFF5A5A5A;
const COUNT_COLOR: u32 = 0xFFFFFFFF;
const EMPTY_COLOR: u32 = 0xFFA0A0A0;

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for shulker in Shulker::all() {
            let key = r.item_key(&shulker.item_id());
            r.item_part(key, ShulkerPreview { shulker });
        }
    }
}

/// La parte de una Shulker Box concreta; el color solo cambia la cabecera.
struct ShulkerPreview {
    shulker: Shulker,
}

#[mod_api::horizon_part]
impl ItemPart for ShulkerPreview {
    fn tooltip_component(&self, _: &dyn ClientHost, event: &mut TooltipComponentEvent<'_>) -> Option<[f32; 2]> {
        Some(layout::size(!contents::has_items(event.stack)))
    }

    fn tooltip_component_draw(&self, host: &dyn ClientHost, event: &mut TooltipComponentDrawEvent<'_>) {
        let empty = !contents::has_items(event.stack);
        let header = header_text(host, event.stack, self.shulker);
        let slots = if empty { Vec::new() } else { contents::read(host, event.stack) };
        draw_panel(event.draw, event.origin, &header, self.shulker, &slots, empty);
    }
}

/// El nombre del objeto: el personalizado si lo tiene, y si no el de su color en el idioma del jugador.
fn header_text(host: &dyn ClientHost, stack: &ItemStack, shulker: Shulker) -> Text {
    stack
        .display_name(host)
        .unwrap_or_else(|| Text::translate(shulker.name_key(), Vec::new()))
}

fn argb(rgb: u32) -> u32 {
    0xFF00_0000 | rgb
}

/// Una pieza del cuerpo del panel, ya colocada en GUI píxeles.
#[derive(Debug, PartialEq)]
enum Piece {
    /// Fondo de un hueco, ocupado o no.
    Cell([f32; 2]),
    /// El icono del objeto de la posición `slot`.
    Icon { slot: usize, at: [f32; 2] },
    /// La cantidad del objeto, ya alineada a la derecha de su icono.
    Count { text: String, at: [f32; 2] },
}

/// Coloca el cuerpo del panel: primero los 27 huecos (para que nada tape un icono) y luego, por
/// posición, el icono y la cantidad de cada objeto. `counts[i]` es la cantidad de la posición `i`
/// (`None` si está vacía); la cantidad solo se escribe cuando hay más de uno.
fn plan(origin: [f32; 2], counts: &[Option<u32>], text_width: &dyn Fn(&str) -> f32) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = (0..layout::SLOTS)
        .map(|slot| Piece::Cell(layout::cell_origin(origin, slot)))
        .collect();
    for (slot, count) in counts.iter().enumerate().take(layout::SLOTS) {
        let Some(count) = *count else { continue };
        let icon = layout::icon_origin(layout::cell_origin(origin, slot));
        pieces.push(Piece::Icon { slot, at: icon });
        if count > 1 {
            let text = count.to_string();
            let at = layout::count_origin(icon, text_width(&text));
            pieces.push(Piece::Count { text, at });
        }
    }
    pieces
}

/// Dibuja el panel con su esquina superior izquierda en `origin`. `slots` trae las 27 posiciones
/// (o ninguna cuando `empty`); el tamaño ocupado es siempre `layout::size(empty)`.
fn draw_panel(
    draw: &mut dyn DrawContext,
    origin: [f32; 2],
    header: &Text,
    shulker: Shulker,
    slots: &[Option<ItemStack>],
    empty: bool,
) {
    let [width, height] = layout::size(empty);
    draw.fill([origin[0], origin[1], width, height], PANEL_FILL);

    draw_header(draw, origin, header, shulker);

    if empty {
        let _ = draw.gui_paint(&[GuiDraw::Text {
            text: Text::translate(EMPTY_KEY, Vec::new()),
            x: (origin[0] + layout::PAD).round() as i32,
            y: (origin[1] + layout::HEADER_H + 3.0).round() as i32,
            color: EMPTY_COLOR,
            shadow: false,
        }]);
        return;
    }

    let counts: Vec<Option<u32>> = slots.iter().map(|s| s.as_ref().map(ItemStack::count)).collect();
    let pieces = plan(origin, &counts, &|text| draw.text_width(text));
    for piece in pieces {
        match piece {
            Piece::Cell(at) => draw_cell(draw, at),
            Piece::Icon { slot, at } => {
                if let Some(Some(stack)) = slots.get(slot) {
                    draw.item_stack(stack, at, layout::ICON);
                }
            }
            Piece::Count { text, at } => draw.text(&text, at, COUNT_COLOR, true),
        }
    }
}

/// Nombre a la izquierda, recortado al panel, y una raya con el color exacto de la caja debajo.
fn draw_header(draw: &mut dyn DrawContext, origin: [f32; 2], header: &Text, shulker: Shulker) {
    let [width, _] = layout::size(true);
    let clip = [origin[0] + layout::PAD, origin[1], width - 2.0 * layout::PAD, layout::HEADER_H];
    let opened = draw.push_clip(clip).is_ok();
    let _ = draw.gui_paint(&[GuiDraw::Text {
        text: header.clone(),
        x: (origin[0] + layout::PAD).round() as i32,
        y: (origin[1] + 2.0).round() as i32,
        color: argb(shulker.text_rgb()),
        shadow: true,
    }]);
    if opened {
        let _ = draw.pop_clip();
    }
    draw.fill(
        [origin[0] + layout::PAD, origin[1] + layout::HEADER_H - 2.0, width - 2.0 * layout::PAD, 1.0],
        argb(shulker.rgb()),
    );
}

/// Un hueco vacío: fondo con un borde oscuro arriba y a la izquierda y uno claro abajo y a la derecha.
fn draw_cell(draw: &mut dyn DrawContext, cell: [f32; 2]) {
    let c = layout::CELL;
    draw.fill([cell[0], cell[1], c, c], CELL_LIGHT);
    draw.fill([cell[0], cell[1], c - 1.0, c - 1.0], CELL_SHADOW);
    draw.fill([cell[0] + 1.0, cell[1] + 1.0, c - 2.0, c - 2.0], CELL_FILL);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que se pintó, en orden.
    #[derive(Debug, PartialEq)]
    enum Op {
        Fill([f32; 4], u32),
        Paint(Vec<GuiDraw>),
        PushClip,
        PopClip,
    }

    /// Un `DrawContext` que solo anota las llamadas.
    #[derive(Default)]
    struct Recorder {
        ops: Vec<Op>,
    }

    impl DrawContext for Recorder {
        fn fill(&mut self, rect: [f32; 4], argb: u32) {
            self.ops.push(Op::Fill(rect, argb));
        }
        fn gui_paint(&mut self, draws: &[GuiDraw]) -> Result<(), mod_api::TextFormError> {
            self.ops.push(Op::Paint(draws.to_vec()));
            Ok(())
        }
        fn push_clip(&mut self, _: [f32; 4]) -> Result<(), mod_api::GuiClipRefusal> {
            self.ops.push(Op::PushClip);
            Ok(())
        }
        fn pop_clip(&mut self) -> Result<(), mod_api::GuiClipRefusal> {
            self.ops.push(Op::PopClip);
            Ok(())
        }
    }

    /// Cada carácter mide 6 px.
    fn width(text: &str) -> f32 {
        6.0 * text.chars().count() as f32
    }

    fn red() -> Shulker {
        Shulker { dye: palette::DYES.iter().position(|d| d.name == "red") }
    }

    fn counts(filled: &[(usize, u32)]) -> Vec<Option<u32>> {
        let mut counts = vec![None; layout::SLOTS];
        for (slot, count) in filled {
            counts[*slot] = Some(*count);
        }
        counts
    }

    fn icons(pieces: &[Piece]) -> Vec<(usize, [f32; 2])> {
        pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Icon { slot, at } => Some((*slot, *at)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn el_plan_siempre_trae_las_27_celdas_aunque_este_vacio() {
        let pieces = plan([0.0, 0.0], &counts(&[]), &width);
        assert_eq!(pieces.len(), layout::SLOTS);
        assert!(pieces.iter().all(|p| matches!(p, Piece::Cell(_))));
    }

    #[test]
    fn los_objetos_se_colocan_en_su_posicion_y_los_huecos_se_conservan() {
        let origin = [100.0, 50.0];
        let pieces = plan(origin, &counts(&[(0, 64), (13, 1), (26, 5)]), &width);
        let expected: Vec<(usize, [f32; 2])> = [0, 13, 26]
            .into_iter()
            .map(|slot| (slot, layout::icon_origin(layout::cell_origin(origin, slot))))
            .collect();
        assert_eq!(icons(&pieces), expected);
        let cells = pieces.iter().filter(|p| matches!(p, Piece::Cell(_))).count();
        assert_eq!(cells, layout::SLOTS);
    }

    #[test]
    fn las_celdas_van_antes_que_los_iconos() {
        let pieces = plan([0.0, 0.0], &counts(&[(0, 3), (26, 3)]), &width);
        let first_icon = pieces.iter().position(|p| matches!(p, Piece::Icon { .. })).unwrap();
        let last_cell = pieces.iter().rposition(|p| matches!(p, Piece::Cell(_))).unwrap();
        assert!(last_cell < first_icon);
    }

    #[test]
    fn la_cantidad_solo_se_escribe_cuando_hay_mas_de_uno() {
        let pieces = plan([0.0, 0.0], &counts(&[(0, 64), (1, 1), (2, 5)]), &width);
        let texts: Vec<&str> = pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Count { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["64", "5"]);
    }

    #[test]
    fn la_cantidad_queda_dentro_de_su_celda_y_pegada_a_la_derecha() {
        for count in [2u32, 9, 64, 99] {
            let origin = [100.0, 50.0];
            let pieces = plan(origin, &counts(&[(4, count)]), &width);
            let cell = layout::cell_origin(origin, 4);
            let Some(Piece::Count { text, at }) = pieces.iter().find(|p| matches!(p, Piece::Count { .. })) else {
                panic!("falta la cantidad de {count}");
            };
            let w = width(text);
            assert!(at[0] >= cell[0] && at[0] + w <= cell[0] + layout::CELL, "x con {count}");
            assert!(at[1] >= cell[1] && at[1] + 8.0 <= cell[1] + layout::CELL, "y con {count}");
            // El borde derecho es el mismo con una o dos cifras.
            assert_eq!(at[0] + w, layout::icon_origin(cell)[0] + 17.0);
        }
    }

    #[test]
    fn un_plan_con_mas_de_27_posiciones_ignora_el_resto() {
        let mut many = vec![Some(1); 40];
        many[30] = Some(64);
        let pieces = plan([0.0, 0.0], &many, &width);
        assert_eq!(icons(&pieces).len(), layout::SLOTS);
    }

    #[test]
    fn la_caja_vacia_muestra_el_mensaje_y_ninguna_celda() {
        let mut recorder = Recorder::default();
        let header = Text::translate(red().name_key(), Vec::new());
        draw_panel(&mut recorder, [100.0, 50.0], &header, red(), &[], true);
        let texts: Vec<Text> = recorder
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Paint(draws) => Some(draws),
                _ => None,
            })
            .flatten()
            .filter_map(|d| match d {
                GuiDraw::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&Text::translate(EMPTY_KEY, Vec::new())));
        assert!(texts.contains(&header));
        let cells = recorder.ops.iter().filter(|op| matches!(op, Op::Fill(_, c) if *c == CELL_FILL)).count();
        assert_eq!(cells, 0);
    }

    #[test]
    fn la_cabecera_lleva_el_color_de_la_caja() {
        let mut recorder = Recorder::default();
        let header = Text::translate(red().name_key(), Vec::new());
        draw_panel(&mut recorder, [100.0, 50.0], &header, red(), &vec![None; layout::SLOTS], false);
        let stripe = recorder.ops.iter().find_map(|op| match op {
            Op::Fill(rect, color) if rect[3] == 1.0 => Some(*color),
            _ => None,
        });
        assert_eq!(stripe, Some(0xFF00_0000 | red().rgb()));
        let header_color = recorder.ops.iter().find_map(|op| match op {
            Op::Paint(draws) => draws.iter().find_map(|d| match d {
                GuiDraw::Text { color, .. } => Some(*color),
                _ => None,
            }),
            _ => None,
        });
        assert_eq!(header_color, Some(0xFF00_0000 | red().text_rgb()));
    }

    #[test]
    fn todo_se_pinta_dentro_del_panel_y_los_recortes_quedan_cerrados() {
        for empty in [false, true] {
            let mut recorder = Recorder::default();
            let header = Text::literal("x");
            let slots = if empty { Vec::new() } else { vec![None; layout::SLOTS] };
            draw_panel(&mut recorder, [100.0, 50.0], &header, red(), &slots, empty);
            let [w, h] = layout::size(empty);
            for op in &recorder.ops {
                if let Op::Fill(r, _) = op {
                    assert!(r[0] >= 100.0 && r[1] >= 50.0, "{r:?}");
                    assert!(r[0] + r[2] <= 100.0 + w && r[1] + r[3] <= 50.0 + h, "{r:?}");
                }
            }
            let pushes = recorder.ops.iter().filter(|op| **op == Op::PushClip).count();
            let pops = recorder.ops.iter().filter(|op| **op == Op::PopClip).count();
            assert_eq!(pushes, pops);
        }
    }

    #[test]
    fn se_registra_una_parte_por_cada_caja() {
        assert_eq!(Shulker::all().count(), 17);
    }
}
