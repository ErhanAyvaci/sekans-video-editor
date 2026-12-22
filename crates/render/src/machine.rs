//! Turns the parts of the arms into shapes. It knows materials but no styles, so new styles need
//! nothing here.

use bytemuck::{Pod, Zeroable};
use sekans_sim::{Arena, Ball, Material, Part, Shape as Form, Snapshot};

use crate::{
    scene::{
        ARMS, FACE, HOT_FACE, HUB, KIND_BASE, KIND_BODY, KIND_ELLIPSE, KIND_ROD, KIND_UNION, Shape,
        minus,
    },
    style::{BASE, BODY, HOUSING, ROD, Style},
};

/// More pieces than this are not drawn.
pub(crate) const MAX_PIECES: usize = 64;

/// Points closer than this are the same, in pixels.
const SAME: f32 = 0.5;
/// Thickness of the hardened top of a base without any face above it.
const USUAL_FACE: f32 = 6.0;

/// A bar with round ends or a triangle with round corners; must match `Piece` in `scene.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Piece {
    /// From the center of its shape.
    start: [f32; 2],
    /// From the start to the other end or the second corner.
    way: [f32; 2],
    /// From the start to the third corner.
    third: [f32; 2],
    half_width: f32,
    /// 1 for a triangle, 0 for a bar.
    is_triangle: f32,
}

impl Piece {
    /// In video pixels. `None` for shapes without an outline of their own.
    fn of(form: Form) -> Option<Self> {
        let bar = |start, end, thickness: f32| Self {
            start,
            way: minus(end, start),
            third: [0.0; 2],
            half_width: thickness / 2.0,
            is_triangle: 0.0,
        };
        match form {
            Form::Bar { ends, thickness } => Some(bar(ends[0], ends[1], thickness)),
            Form::Disc { center, radius } => Some(bar(center, center, 2.0 * radius)),
            Form::Triangle([a, b, c]) => Some(Self {
                third: minus(c, a),
                is_triangle: 1.0,
                ..bar(a, b, 0.0)
            }),
            Form::Below(_) => None,
        }
    }

    fn corners(&self) -> impl Iterator<Item = [f32; 2]> + Clone {
        let count = if self.is_triangle > 0.0 { 3 } else { 2 };
        [[0.0; 2], self.way, self.third]
            .map(|way| [self.start[0] + way[0], self.start[1] + way[1]])
            .into_iter()
            .take(count)
    }

    fn sides(&self) -> impl Iterator<Item = [[f32; 2]; 2]> {
        let [a, b, c] = [[0.0; 2], self.way, self.third]
            .map(|way| [self.start[0] + way[0], self.start[1] + way[1]]);
        let count = if self.is_triangle > 0.0 { 3 } else { 1 };
        [[a, b], [b, c], [c, a]].into_iter().take(count)
    }

    /// Whether the middle lines or corners meet.
    fn is_joined_to(&self, other: &Self) -> bool {
        self.corners()
            .any(|a| other.corners().any(|b| length(minus(a, b)) < SAME))
    }

    /// Distance of a point from the outline, negative inside.
    fn outside(&self, point: [f32; 2]) -> f32 {
        let nearest = self
            .sides()
            .map(|side| distance(point, side))
            .fold(f32::INFINITY, f32::min);
        let mut turns = self.sides().map(|[a, b]| {
            let ([wx, wy], [px, py]) = (minus(b, a), minus(point, a));
            wx * py - wy * px >= 0.0
        });
        let [way, third] = [self.way, self.third];
        // Without an area nothing is inside.
        let has_area = (way[0] * third[1] - way[1] * third[0]).abs() > 0.01;
        let inside = self.is_triangle > 0.0 && has_area && {
            let first = turns.next();
            turns.all(|turn| Some(turn) == first)
        };
        if inside {
            -nearest - self.half_width
        } else {
            nearest - self.half_width
        }
    }
}

fn length([x, y]: [f32; 2]) -> f32 {
    x.hypot(y)
}

fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn distance(point: [f32; 2], [a, b]: [[f32; 2]; 2]) -> f32 {
    let (way, from) = (minus(b, a), minus(point, a));
    let share = (dot(from, way) / dot(way, way).max(1e-3)).clamp(0.0, 1.0);
    length(minus(from, way.map(|part| part * share)))
}

fn middle([a, b]: [[f32; 2]; 2]) -> [f32; 2] {
    [0, 1].map(|axis| f32::midpoint(a[axis], b[axis]))
}

/// The arms of one frame as shapes.
#[derive(Default)]
pub(crate) struct Machine {
    /// Balls and particles pass in front of these.
    pub(crate) behind: Vec<Shape>,
    /// Below the ring.
    pub(crate) base: Vec<Shape>,
    pub(crate) front: Vec<Shape>,
    faces: Vec<Face>,
}

/// Middle line of a hardened plate.
struct Face {
    ends: [[f32; 2]; 2],
    thickness: f32,
    pressure: f32,
}

impl Machine {
    pub(crate) fn build(&mut self, snapshot: &Snapshot, style: &Style, pieces: &mut Vec<Piece>) {
        self.behind.clear();
        self.base.clear();
        self.front.clear();
        self.faces.clear();
        pieces.clear();
        let parts = &snapshot.parts;
        let arena = &snapshot.arena;
        // Everything of these materials is put together where the first part of it comes.
        let (mut has_tubes, mut has_bodies) = (false, false);
        for part in parts {
            match (part.material, part.shape) {
                (_, Form::Below(height)) => {
                    let outer = arena.radius + style.ring_width / 2.0;
                    self.add_base(parts, arena, outer, height, part.pressure);
                }
                (Material::Neon, _) => {
                    if !std::mem::replace(&mut has_tubes, true) {
                        let tubes = parts.iter().filter(|part| part.material == Material::Neon);
                        let tubes = tubes.filter_map(|part| Piece::of(part.shape));
                        self.front.extend(union(tubes, ARMS, pieces));
                    }
                }
                (Material::Hub, form) => self.front.extend(plain(form, HUB, pieces)),
                (Material::Face, form) => {
                    if let Form::Bar { ends, thickness } = form {
                        self.faces.push(Face {
                            ends,
                            thickness,
                            pressure: part.pressure,
                        });
                    }
                    let face = plain(form, FACE, pieces);
                    self.front.extend(face.map(|face| hot(face, part.pressure)));
                }
                (Material::Piston, Form::Bar { ends, thickness }) => {
                    self.behind.push(rod(ends, thickness, ROD, 0.0));
                }
                (Material::Cylinder, Form::Bar { ends, thickness }) => {
                    self.add_cylinder(arena, ends, thickness);
                }
                _ => {
                    if !std::mem::replace(&mut has_bodies, true) {
                        self.add_bodies(parts, pieces);
                    }
                }
            }
        }
    }

    /// Light of a balloon that gets out between two faces although they hide the balloon itself.
    /// `shape` is what the balloon looks like.
    pub(crate) fn leak(&self, balloon: &Ball, shape: &Shape) -> Option<Shape> {
        /// Pixels.
        const HALF_WIDTH: f32 = 2.0;
        let gap = |face: &Face| distance(balloon.center, face.ends) - face.thickness / 2.0;
        let face = self.faces.iter().min_by(|a, b| gap(a).total_cmp(&gap(b)))?;
        let closed = 1.0 - (gap(face) / HALF_WIDTH - 1.0).clamp(0.0, 1.0);
        let strength = closed * heat(face.pressure);
        let [x, y] = minus(face.ends[1], face.ends[0]);
        (strength > 0.0).then(|| Shape {
            // Its direction is that in which the balloon is pressed.
            angle: x.atan2(-y),
            radius: HALF_WIDTH.min(shape.half_width),
            blur: 1.0,
            opacity: strength,
            kind: KIND_ELLIPSE,
            ..*shape
        })
    }

    /// The housing with a thicker rim at its mouth and a flange at the wall.
    fn add_cylinder(&mut self, arena: &Arena, ends: [[f32; 2]; 2], thickness: f32) {
        let [a, b] = ends.map(|end| length(minus(end, arena.center)));
        let [outer, inner] = if a >= b { ends } else { [ends[1], ends[0]] };
        let way = minus(inner, outer);
        let long = length(way) + thickness / 2.0;
        let along = way.map(|part| part / length(way).max(1e-3));
        let at = |along_it: f32| [0, 1].map(|axis| outer[axis] + along[axis] * along_it);
        let mut ring = |from: f32, to: f32, width: f32, lift: f32| {
            let shape = rod([at(from), at(to)], width * thickness, HOUSING, lift);
            self.behind.push(shape);
        };
        ring(-thickness / 2.0, long, 1.0, 0.0);
        let rim = (0.18 * thickness).clamp(2.0, 12.0);
        ring(long - rim, long, 1.14, 0.2);
        if long > 5.0 * rim {
            ring(-thickness / 2.0, rim, 1.3, 0.2);
        }
    }

    /// A solid base with a hardened top, which gets hot where faces press on it.
    fn add_base(&mut self, parts: &[Part], arena: &Arena, outer: f32, height: f32, pressure: f32) {
        let faces = || {
            parts.iter().filter_map(|part| match part.shape {
                Form::Bar { ends, thickness } if part.material == Material::Face => {
                    Some((ends, thickness))
                }
                _ => None,
            })
        };
        let below = height - arena.center[1];
        let half = (outer * outer - below * below).max(0.0).sqrt();
        let thickness = faces()
            .map(|(_, thickness)| thickness)
            .reduce(f32::max)
            .unwrap_or(USUAL_FACE);
        let strip = |from: f32, to: f32| {
            let y = height + thickness / 2.0;
            Shape::capsule([from, y], [to, y], thickness / 2.0, FACE)
        };
        let [left, _] = arena.center;
        let span = faces()
            .flat_map(|(ends, _)| ends)
            .map(|[x, _]| x)
            .fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], x| {
                [low.min(x), high.max(x)]
            });
        let heat = if span[0] < span[1] {
            heat(pressure)
        } else {
            0.0
        };
        self.base.push(Shape {
            kind: KIND_BASE,
            material: BASE,
            heat,
            details: [below, span[0] - left, span[1] - left].map(|value| value.clamp(-1e4, 1e4)),
            ..Shape::disc(arena.center, outer, BASE)
        });
        self.base.push(strip(left - half, left + half));
        if heat > 0.0 {
            self.base.push(hot(strip(span[0], span[1]), pressure));
        }
    }

    fn add_bodies(&mut self, parts: &[Part], pieces: &mut Vec<Piece>) {
        let is_body = |part: &&Part| match part.material {
            Material::Steel | Material::Table => true,
            // Bars are rods.
            Material::Piston | Material::Cylinder => !matches!(part.shape, Form::Bar { .. }),
            _ => false,
        };
        let bars = |material: Material| {
            parts.iter().filter_map(move |part| match part.shape {
                Form::Bar { ends, thickness } if part.material == material => {
                    Some((ends, thickness, part.pressure))
                }
                _ => None,
            })
        };
        let all: Vec<Piece> = parts
            .iter()
            .filter(is_body)
            .filter_map(|part| Piece::of(part.shape))
            .collect();
        for body in connected(rounded(all)) {
            let outside = |point| {
                let pieces = body.iter().map(|piece| piece.outside(point));
                pieces.fold(f32::INFINITY, f32::min)
            };
            let first = pieces.len() as u32;
            let Some(mut shape) = union(body.iter().copied(), BODY, pieces) else {
                continue;
            };
            shape.kind = KIND_BODY;

            // The plate is the bar that carries the face. Everything on the surface follows it.
            let face = bars(Material::Face).find(|(ends, ..)| outside(middle(*ends)) < SAME);
            let plate = face.and_then(|(face, _, pressure)| {
                let gap = |ends: [[f32; 2]; 2]| length(minus(middle(ends), middle(face)));
                bars(Material::Steel)
                    .filter(|(ends, ..)| outside(middle(*ends)) < 0.0)
                    .min_by(|a, b| gap(a.0).total_cmp(&gap(b.0)))
                    .map(|(ends, thickness, _)| (face, pressure, ends, thickness))
            });
            if let Some((face, pressure, [a, b], thickness)) = plate {
                let center = middle([a, b]);
                let moved = minus(shape.center, center);
                for piece in &mut pieces[first as usize..] {
                    piece.start = [0, 1].map(|axis| piece.start[axis] + moved[axis]);
                }
                let mut away = minus(center, middle(face));
                if length(away) < SAME {
                    // The face is as thick as the plate, so only the rest of the body tells.
                    away = minus(shape.center, middle(face));
                }
                let half_length = length(minus(b, a)) / 2.0;
                // The shortest plate is a disc.
                let [x, y] = if half_length > SAME {
                    minus(b, a)
                } else {
                    [away[1], -away[0]]
                };
                // Turned so that the second axis points away from the face.
                let turn = if x * away[1] - y * away[0] >= 0.0 {
                    1.0
                } else {
                    -1.0
                };
                shape.angle = (turn * y).atan2(turn * x);
                shape.radius += length(moved);
                shape.center = center;
                shape.half_width = thickness / 2.0;
                shape.heat = heat(pressure);
                shape.details[0] = half_length;
            }

            for ([a, b], thickness, _) in bars(Material::Piston) {
                let [inner, outer] = if outside(a) < outside(b) {
                    [a, b]
                } else {
                    [b, a]
                };
                if outside(inner) >= 0.0 {
                    continue;
                }
                let along = [shape.angle.cos(), shape.angle.sin()];
                shape.details[1] = dot(minus(inner, shape.center), along);
                shape.details[2] = 0.62 * thickness;
                // A collar where the rod leaves the body.
                let way = minus(outer, inner);
                let long = length(way).max(1e-3);
                let at = |along: f32| [0, 1].map(|axis| inner[axis] + way[axis] / long * along);
                let mut end = 0.0;
                while end < long && outside(at(end)) < -0.1 {
                    end += (-outside(at(end))).max(0.5);
                }
                let height = (0.3 * thickness).clamp(1.5, 11.0);
                let mut collar = |top: f32, width: f32| {
                    let ends = [at(end - thickness), at(end + top)];
                    self.behind.push(rod(ends, width * thickness, HOUSING, 0.2));
                };
                // A flat back has room for a wide bracket below the collar.
                let [x, y] = way.map(|part| part / long * 2.0 * thickness);
                let beside = [[-y, x], [y, -x]]
                    .map(|side| outside([0, 1].map(|axis| at(end)[axis] + side[axis])).abs());
                if beside.iter().all(|gap| *gap < 1.0) {
                    collar(2.2 * height, 2.1);
                    collar(height, 3.6);
                } else {
                    collar(height, 1.42);
                }
            }
            self.front.push(shape);
        }
    }
}

/// How hot a face is. It only starts to glow when the press meets resistance.
fn heat(pressure: f32) -> f32 {
    let share = ((pressure - 0.74) / 0.24).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// Heated by `pressure`, with a flash of light while the press is closed.
fn hot(shape: Shape, pressure: f32) -> Shape {
    let closed = ((pressure - 0.985) / 0.015).clamp(0.0, 1.0);
    Shape {
        heat: heat(pressure),
        hot: HOT_FACE,
        glow: shape.glow * (1.0 + 0.8 * closed),
        ..shape
    }
}

fn plain(form: Form, material: u32, pieces: &mut Vec<Piece>) -> Option<Shape> {
    match form {
        Form::Disc { center, radius } => {
            (radius > 0.0).then(|| Shape::disc(center, radius, material))
        }
        Form::Bar { ends, thickness } => {
            Some(Shape::capsule(ends[0], ends[1], thickness / 2.0, material))
        }
        form => union(Piece::of(form).into_iter(), material, pieces),
    }
}

/// With straight ends.
fn rod(ends: [[f32; 2]; 2], thickness: f32, surface: u32, lift: f32) -> Shape {
    let [x, y] = minus(ends[1], ends[0]);
    Shape {
        radius: x.hypot(y) / 2.0,
        angle: y.atan2(x),
        details: [lift, 0.0, 0.0],
        kind: KIND_ROD,
        ..Shape::disc(middle(ends), thickness / 2.0, surface)
    }
}

/// One shape made of all `solids`.
fn union(
    solids: impl Iterator<Item = Piece> + Clone,
    material: u32,
    pieces: &mut Vec<Piece>,
) -> Option<Shape> {
    let room = MAX_PIECES - pieces.len();
    let solids = solids.take(room);
    let widest = solids.clone().map(|piece| piece.half_width);
    let widest = widest.reduce(f32::max)?.max(0.5);
    let corners = solids.clone().flat_map(|piece| {
        let corners: Vec<_> = piece.corners().collect();
        corners
    });
    // Middle of the box around them.
    let center = [0, 1].map(|axis| {
        let places = corners.clone().map(|corner| corner[axis]);
        let low = places.clone().fold(f32::INFINITY, f32::min);
        let high = places.fold(f32::NEG_INFINITY, f32::max);
        f32::midpoint(low, high)
    });
    let reach = corners.map(|corner| {
        let [x, y] = minus(corner, center);
        x.abs().max(y.abs())
    });
    let shape = Shape {
        radius: reach.fold(0.0, f32::max),
        kind: KIND_UNION,
        pieces: [pieces.len() as u32, solids.clone().count() as u32],
        ..Shape::disc(center, widest, material)
    };
    pieces.extend(solids.map(|piece| Piece {
        start: minus(piece.start, center),
        ..piece
    }));
    Some(shape)
}

/// A triangle with a bar on every side is one triangle with round corners. Without that, the edges
/// of the bars would show inside of it.
fn rounded(mut pieces: Vec<Piece>) -> Vec<Piece> {
    let triangles: Vec<Piece> = pieces
        .iter()
        .filter(|piece| piece.is_triangle > 0.0)
        .copied()
        .collect();
    for triangle in triangles {
        let is_side = |piece: &Piece| {
            piece.is_triangle == 0.0
                && triangle.sides().any(|[a, b]| {
                    let near = |a, b| length(minus(a, b)) < SAME;
                    let [start, end] = piece.sides().next().unwrap_or_default();
                    (near(a, start) && near(b, end)) || (near(a, end) && near(b, start))
                })
        };
        let widths: Vec<f32> = pieces
            .iter()
            .filter(|piece| is_side(piece))
            .map(|piece| piece.half_width)
            .collect();
        if widths.len() == 3 && widths.iter().all(|width| (width - widths[0]).abs() < 0.01) {
            pieces.retain(|piece| !is_side(piece));
            for piece in &mut pieces {
                if *piece == triangle {
                    piece.half_width = widths[0];
                }
            }
        }
    }
    pieces
}

/// Groups of pieces that are joined to each other. Bodies that only touch stay apart.
fn connected(mut pieces: Vec<Piece>) -> Vec<Vec<Piece>> {
    let mut bodies = Vec::new();
    while !pieces.is_empty() {
        let mut body = vec![pieces.remove(0)];
        let mut next = 0;
        while next < body.len() {
            let current = body[next];
            let (joined, rest) = pieces
                .into_iter()
                .partition(|piece| piece.is_joined_to(&current));
            pieces = rest;
            body.extend::<Vec<_>>(joined);
            next += 1;
        }
        bodies.push(body);
    }
    bodies
}
