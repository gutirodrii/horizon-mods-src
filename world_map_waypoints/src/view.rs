//! La vista: qué trozo del mundo se ve y a qué tamaño, con acercamiento continuo y suave. Puro.

/// Límites del zoom: logaritmo en base 2 de los píxeles de interfaz por bloque.
pub const ZOOM_MIN: f64 = -4.0;
pub const ZOOM_MAX: f64 = 3.0;
pub const ZOOM_DEFAULT: f64 = 0.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Bloque (x, z) en el centro del mapa.
    pub center: [f64; 2],
    zoom: f64,
    target: f64,
    /// Bloque que no se mueve mientras se acerca o aleja, y su desvío del centro en píxeles.
    anchor: Option<([f64; 2], [f64; 2])>,
}

impl Default for View {
    fn default() -> Self {
        View { center: [0.0; 2], zoom: ZOOM_DEFAULT, target: ZOOM_DEFAULT, anchor: None }
    }
}

impl View {
    /// Píxeles de interfaz por bloque.
    pub fn ppb(&self) -> f64 {
        self.zoom.exp2()
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    pub fn set_zoom(&mut self, zoom: f64) {
        self.zoom = if zoom.is_finite() { zoom.clamp(ZOOM_MIN, ZOOM_MAX) } else { ZOOM_DEFAULT };
        self.target = self.zoom;
        self.anchor = None;
    }

    pub fn go_to(&mut self, center: [f64; 2]) {
        self.center = center;
        self.anchor = None;
    }

    pub fn to_world(&self, rect: [f32; 4], at: [f32; 2]) -> [f64; 2] {
        let o = offset(rect, at);
        [self.center[0] + o[0] / self.ppb(), self.center[1] + o[1] / self.ppb()]
    }

    pub fn to_screen(&self, rect: [f32; 4], world: [f64; 2]) -> [f32; 2] {
        let p = self.ppb();
        [
            (f64::from(rect[0] + rect[2] / 2.0) + (world[0] - self.center[0]) * p) as f32,
            (f64::from(rect[1] + rect[3] / 2.0) + (world[1] - self.center[1]) * p) as f32,
        ]
    }

    /// Pide `steps` de zoom (1 = el doble) dejando quieto lo que hay bajo `at`.
    pub fn zoom_at(&mut self, rect: [f32; 4], at: [f32; 2], steps: f64) {
        self.anchor = Some((self.to_world(rect, at), offset(rect, at)));
        self.target = (self.target + steps).clamp(ZOOM_MIN, ZOOM_MAX);
    }

    pub fn pan(&mut self, dx: f64, dy: f64) {
        let p = self.ppb();
        self.center[0] -= dx / p;
        self.center[1] -= dy / p;
        self.anchor = None;
    }

    /// Avanza la animación `dt` segundos.
    pub fn animate(&mut self, dt: f64) {
        let left = self.target - self.zoom;
        if left == 0.0 {
            return;
        }
        self.zoom = if left.abs() < 0.004 { self.target } else { self.zoom + left * (1.0 - (-dt * 16.0).exp()) };
        if let Some((world, off)) = self.anchor {
            let p = self.ppb();
            self.center = [world[0] - off[0] / p, world[1] - off[1] / p];
        }
    }
}

fn offset(rect: [f32; 4], at: [f32; 2]) -> [f64; 2] {
    [f64::from(at[0] - rect[0] - rect[2] / 2.0), f64::from(at[1] - rect[1] - rect[3] / 2.0)]
}

/// Paso de la cuadrícula en bloques: potencia de 2 que deje al menos `min_px` entre líneas.
pub fn grid_step(ppb: f64, min_px: f64) -> i64 {
    let mut step = 16i64;
    while step as f64 * ppb < min_px && step < 1 << 20 {
        step *= 2;
    }
    step
}

/// Barra de escala: la mayor longitud redonda que quepa en `max_px`, y lo que mide.
pub fn scale_bar(ppb: f64, max_px: f64) -> (i64, f32) {
    let mut best = 1i64;
    let mut unit = 1i64;
    while unit <= 100_000 {
        for m in [1, 2, 5] {
            if (unit * m) as f64 * ppb <= max_px {
                best = unit * m;
            }
        }
        unit *= 10;
    }
    (best, (best as f64 * ppb) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: [f32; 4] = [10.0, 20.0, 200.0, 100.0];

    #[test]
    fn screen_and_world_agree() {
        let mut v = View::default();
        v.go_to([100.0, -50.0]);
        v.set_zoom(1.0);
        assert_eq!(v.to_screen(RECT, [100.0, -50.0]), [110.0, 70.0]);
        assert_eq!(v.to_world(RECT, [120.0, 70.0]), [105.0, -50.0]);
        v.pan(10.0, 0.0);
        assert_eq!(v.center, [95.0, -50.0], "arrastrar a la derecha enseña el oeste");
    }

    #[test]
    fn zooming_is_smooth_and_keeps_the_block_under_the_pointer() {
        let mut v = View::default();
        let at = [150.0, 40.0];
        let before = v.to_world(RECT, at);
        v.zoom_at(RECT, at, 1.0);
        let mut last = v.ppb();
        for _ in 0..200 {
            v.animate(1.0 / 120.0);
            assert!(v.ppb() >= last);
            last = v.ppb();
            let now = v.to_world(RECT, at);
            assert!((now[0] - before[0]).abs() < 1e-3 && (now[1] - before[1]).abs() < 1e-3);
        }
        assert_eq!(v.ppb(), 2.0);
        for _ in 0..40 {
            v.zoom_at(RECT, at, -1.0);
        }
        v.animate(100.0);
        assert_eq!(v.ppb(), ZOOM_MIN.exp2());
        v.set_zoom(f64::NAN);
        assert_eq!(v.ppb(), 1.0);
    }

    #[test]
    fn scale_and_grid() {
        assert_eq!(scale_bar(1.0, 70.0), (50, 50.0));
        assert_eq!(scale_bar(0.0625, 70.0), (1000, 62.5));
        assert_eq!(scale_bar(8.0, 70.0), (5, 40.0));
        assert_eq!(grid_step(1.0, 48.0), 64);
        assert_eq!(grid_step(8.0, 48.0), 16);
    }
}
