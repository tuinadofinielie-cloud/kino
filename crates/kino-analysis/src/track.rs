//! Suivi d'un point entre deux images : on cherche, autour de l'endroit prévu,
//! la zone qui ressemble le plus au motif de départ (corrélation croisée
//! normalisée : insensible à un changement de luminosité ou de contraste),
//! puis on affine sous le pixel avec une parabole sur les scores voisins.

use kino_media::Frame;

/// Une image en niveaux de gris (luminance, de 0 à 1), ligne par ligne.
#[derive(Clone)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

impl Gray {
    pub fn new(width: usize, height: usize, data: Vec<f32>) -> Gray {
        assert_eq!(data.len(), width * height, "taille de l'image");
        Gray { width, height, data }
    }

    /// Luminance BT.709 des valeurs RGB (encodées, telles que décodées).
    pub fn from_frame(frame: &Frame) -> Gray {
        let data = frame
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0)
            .collect();
        Gray::new(frame.width as usize, frame.height as usize, data)
    }

    fn at(&self, x: usize, y: usize) -> f32 {
        self.data[y * self.width + x]
    }

    /// Valeur interpolée (bilinéaire) en (x, y), bords prolongés.
    pub fn sample(&self, x: f64, y: f64) -> f32 {
        let x = x.clamp(0.0, (self.width - 1) as f64);
        let y = y.clamp(0.0, (self.height - 1) as f64);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let top = self.at(x0, y0) * (1.0 - fx) + self.at(x1, y0) * fx;
        let bottom = self.at(x0, y1) * (1.0 - fx) + self.at(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

/// Réglages du suivi, en pixels de l'image analysée.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackerOptions {
    /// Demi-côté du motif suivi : un carré de `2 × patch + 1`.
    pub patch: usize,
    /// Distance maximale parcourue d'une image à l'autre (au-delà de la vitesse prévue).
    pub search: usize,
    /// Score (de -1 à 1) sous lequel le point est perdu.
    pub min_score: f64,
}

impl Default for TrackerOptions {
    fn default() -> TrackerOptions {
        TrackerOptions { patch: 15, search: 32, min_score: 0.5 }
    }
}

/// Le résultat d'une image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Retrouvé en (x, y), avec son score (1 = identique).
    Found { x: f64, y: f64, score: f64 },
    /// Rien d'assez ressemblant dans la zone de recherche.
    Lost { score: f64 },
}

/// Suit un point d'image en image.
pub struct Tracker {
    options: TrackerOptions,
    /// Le motif, moyenne retirée, et sa norme.
    template: Vec<f32>,
    norm: f64,
    pos: (f64, f64),
    velocity: (f64, f64),
}

/// Score sous lequel le motif est repris dans l'image courante (son aspect a changé).
const REFRESH: f64 = 0.85;

impl Tracker {
    /// Commence en (x, y) de `frame`. Refuse un point trop près du bord ou
    /// dans une zone sans détail (rien à reconnaître ensuite).
    pub fn new(frame: &Gray, x: f64, y: f64, options: TrackerOptions) -> Result<Tracker, String> {
        let r = options.patch as f64;
        if options.patch == 0 || options.search == 0 {
            return Err("taille du motif et de la recherche : au moins 1 pixel".into());
        }
        if x < r || y < r || x > frame.width as f64 - 1.0 - r || y > frame.height as f64 - 1.0 - r {
            return Err(format!(
                "le point ({x:.1}, {y:.1}) est trop près du bord de l'image ({}×{}) pour un motif de {} pixels",
                frame.width,
                frame.height,
                2 * options.patch + 1
            ));
        }
        let mut tracker = Tracker { options, template: Vec::new(), norm: 0.0, pos: (x, y), velocity: (0.0, 0.0) };
        tracker.take(frame);
        if tracker.norm < 1e-3 {
            return Err(format!("zone sans détail autour de ({x:.0}, {y:.0}) : choisir un point plus contrasté"));
        }
        Ok(tracker)
    }

    /// Le motif autour de la position courante (interpolé sous le pixel).
    fn take(&mut self, frame: &Gray) {
        let r = self.options.patch as i64;
        let (x, y) = self.pos;
        let mut patch: Vec<f32> = Vec::with_capacity(((2 * r + 1) * (2 * r + 1)) as usize);
        for dy in -r..=r {
            for dx in -r..=r {
                patch.push(frame.sample(x + dx as f64, y + dy as f64));
            }
        }
        let mean = patch.iter().map(|&v| v as f64).sum::<f64>() / patch.len() as f64;
        for v in &mut patch {
            *v -= mean as f32;
        }
        self.norm = patch.iter().map(|&v| (v as f64).powi(2)).sum::<f64>().sqrt();
        self.template = patch;
    }

    pub fn position(&self) -> (f64, f64) {
        self.pos
    }

    /// Cherche le point dans l'image suivante.
    pub fn step(&mut self, frame: &Gray) -> Step {
        let r = self.options.patch as i64;
        let s = self.options.search as i64;
        let side = 2 * r + 1;
        let n = (side * side) as f64;
        let (w, h) = (frame.width as i64, frame.height as i64);
        let predicted = (self.pos.0 + self.velocity.0, self.pos.1 + self.velocity.1);
        let (cx, cy) = (predicted.0.round() as i64, predicted.1.round() as i64);
        // Scores de la zone de recherche (NaN : motif qui déborde de l'image).
        let size = (2 * s + 1) as usize;
        let mut scores = vec![f64::NAN; size * size];
        let mut best = (f64::NEG_INFINITY, 0i64, 0i64);
        for oy in -s..=s {
            for ox in -s..=s {
                let (px, py) = (cx + ox, cy + oy);
                if px - r < 0 || py - r < 0 || px + r >= w || py + r >= h {
                    continue;
                }
                let (mut cross, mut sum, mut sq) = (0f64, 0f64, 0f64);
                let mut t = self.template.iter();
                for dy in -r..=r {
                    let row = ((py + dy) * w + px - r) as usize;
                    for &v in &frame.data[row..row + side as usize] {
                        let v = v as f64;
                        cross += *t.next().expect("motif") as f64 * v;
                        sum += v;
                        sq += v * v;
                    }
                }
                let var = (sq - sum * sum / n).max(0.0);
                let score = if var < 1e-12 { 0.0 } else { cross / (self.norm * var.sqrt()) };
                scores[((oy + s) as usize) * size + (ox + s) as usize] = score;
                if score > best.0 {
                    best = (score, ox, oy);
                }
            }
        }
        let (score, ox, oy) = best;
        if score.is_nan() || score < self.options.min_score {
            return Step::Lost { score: if score.is_finite() { score } else { 0.0 } };
        }
        let at = |dx: i64, dy: i64| {
            let (x, y) = (ox + dx + s, oy + dy + s);
            if x < 0 || y < 0 || x >= size as i64 || y >= size as i64 {
                return f64::NAN;
            }
            scores[y as usize * size + x as usize]
        };
        let refine = |l: f64, c: f64, r: f64| {
            let d = l - 2.0 * c + r;
            if !l.is_finite() || !r.is_finite() || d >= 0.0 {
                0.0
            } else {
                (0.5 * (l - r) / d).clamp(-0.5, 0.5)
            }
        };
        let fx = refine(at(-1, 0), score, at(1, 0));
        let fy = refine(at(0, -1), score, at(0, 1));
        let found = ((cx + ox) as f64 + fx, (cy + oy) as f64 + fy);
        self.velocity = (found.0 - self.pos.0, found.1 - self.pos.1);
        self.pos = found;
        if score < REFRESH {
            self.take(frame);
        }
        Step::Found { x: found.0, y: found.1, score }
    }
}
