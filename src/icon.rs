use eframe::egui::IconData;

const SIZE: u32 = 256;
const SAMPLES: u32 = 3;

type Point = (f32, f32);

fn inside(polygon: &[Point], (x, y): Point) -> bool {
    let mut sign = 0.0_f32;
    for (index, &(ax, ay)) in polygon.iter().enumerate() {
        let (bx, by) = polygon[(index + 1) % polygon.len()];
        let cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
        if cross != 0.0 {
            if sign != 0.0 && sign.signum() != cross.signum() {
                return false;
            }
            sign = cross;
        }
    }
    true
}

fn in_tile(x: f32, y: f32, radius: f32) -> bool {
    let size = SIZE as f32;
    let dx = (x - size / 2.0).abs() - (size / 2.0 - radius);
    let dy = (y - size / 2.0).abs() - (size / 2.0 - radius);
    dx.max(0.0).hypot(dy.max(0.0)) <= radius
}

pub fn app_icon() -> IconData {
    let scale = 11.5;
    let center = SIZE as f32 / 2.0;
    let map = |points: &[Point]| -> Vec<Point> {
        points
            .iter()
            .map(|&(x, y)| (center + (x - 0.15) * scale, center + (y + 0.65) * scale))
            .collect()
    };
    let blade = map(&[(-7.7, 5.2), (-0.7, -6.5), (3.2, -6.5), (-3.6, 5.2)]);
    let wing = map(&[(0.0, 5.2), (4.8, -3.2), (8.0, 5.2)]);
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for py in 0..SIZE {
        for px in 0..SIZE {
            // Premultiplied accumulation over sub-samples gives smooth edges.
            let mut acc = [0.0_f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = px as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    if !in_tile(x, y, 58.0) {
                        continue;
                    }
                    let shade = 1.0 - y / SIZE as f32 * 0.35;
                    let mut color = [34.0 * shade, 40.0 * shade, 50.0 * shade];
                    if !in_tile(x, y, 54.0) {
                        color = [60.0, 70.0, 82.0];
                    }
                    if inside(&blade, (x, y)) {
                        color = [152.0, 228.0, 202.0];
                    } else if inside(&wing, (x, y)) {
                        let mix = 0.65;
                        color = color.map(|c| c * (1.0 - mix));
                        color[0] += 152.0 * mix;
                        color[1] += 228.0 * mix;
                        color[2] += 202.0 * mix;
                    }
                    acc[0] += color[0];
                    acc[1] += color[1];
                    acc[2] += color[2];
                    acc[3] += 1.0;
                }
            }
            if acc[3] == 0.0 {
                rgba.extend([0, 0, 0, 0]);
            } else {
                let total = (SAMPLES * SAMPLES) as f32;
                rgba.extend([
                    (acc[0] / acc[3]) as u8,
                    (acc[1] / acc[3]) as u8,
                    (acc[2] / acc[3]) as u8,
                    (acc[3] / total * 255.0) as u8,
                ]);
            }
        }
    }
    IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}
