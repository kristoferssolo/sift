//! The 9-slice frame: four mirrored corners and four tiled edge strips
//!
//! Corners overhang the frame bounds by `overhang` and are `corner` logical
//! pixels square. Between them, each edge is a strip of `thickness` along the
//! bounds, tiled with one dot-chain period at a time and phased so the chain
//! is centred, as the Reliquary mock's CSS background is. The centre slice is
//! empty: the panel draws its surface separately.
use crate::{
    atlas::{self, Sprite},
    geometry::{Inks, PixelRect, Quad, UvMap, snap},
};
use iced::Rectangle;
use sift_game::Game;

/// The measurements and art of a frame
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSpec {
    /// Side of a corner ornament in logical pixels
    pub corner: f32,
    /// How far corners reach outside the frame bounds
    pub overhang: f32,
    /// Depth of an edge strip, measured inward from the bounds
    pub thickness: f32,
    /// Length of one edge tile
    pub period: f32,
    pub corner_sprite: Sprite,
    pub edge_sprite: Sprite,
}

impl FrameSpec {
    /// The frame of a game, from its tokens and edge art
    #[must_use]
    pub fn new(game: Game) -> Self {
        let tokens = sift_theme::tokens(game);
        let edge_sprite = atlas::edge(game);
        let (period, _) = edge_sprite.logical_size();
        Self {
            corner: tokens.frame.corner.0,
            // The token is a CSS offset, negative when the corner sits outside
            overhang: -tokens.frame.corner_overhang.0,
            thickness: tokens.frame.inset.0 + tokens.border.hairline.0,
            period,
            corner_sprite: atlas::CORNER,
            edge_sprite,
        }
    }

    /// The logical area the frame draws into
    #[must_use]
    pub fn outer(&self, bounds: Rectangle) -> Rectangle {
        bounds.expand(self.overhang.max(0.0))
    }
}

/// One edge tile: its span along the edge and the part of the period it shows
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tile {
    from: f32,
    to: f32,
    u0: f32,
    u1: f32,
}

/// Tiles `start..end` (logical) with `period`, centred like a CSS background
/// at `center` with `repeat`
///
/// Each tile starts where the previous one ended after snapping, so tiles
/// share edges exactly. The first starts at `snap(start)` and the last ends at
/// `snap(end)`.
fn tiles(start: f32, end: f32, period: f32, scale: f32, mut push: impl FnMut(Tile)) {
    if end <= start {
        return;
    }
    if period <= 0.0 {
        push(Tile {
            from: snap(start, scale),
            to: snap(end, scale),
            u0: 0.0,
            u1: 1.0,
        });
        return;
    }
    let phase = (start + end - period) / 2.0;
    let mut low = period.mul_add(-((phase - start) / period).ceil(), phase);
    let mut from = snap(start, scale);
    loop {
        let high = low + period;
        let (seg_low, seg_high) = (low.max(start), high.min(end));
        let to = snap(seg_high, scale);
        if to > from {
            push(Tile {
                from,
                to,
                u0: (seg_low - low) / period,
                u1: (seg_high - low) / period,
            });
            from = to;
        }
        // The second test stops on precision loss at huge coordinates
        if high >= end || high <= low {
            break;
        }
        low = high;
    }
}

/// Which side of the frame an edge strip lies on
#[derive(Clone, Copy, Debug)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    /// The sprite map for a tile showing `u0..u1` of the period; the sprite's
    /// top row always faces outward
    const fn uv(self, u0: f32, u1: f32) -> UvMap {
        let span = u1 - u0;
        let (origin, along_s, along_t) = match self {
            Self::Top => ([u0, 0.0], [span, 0.0], [0.0, 1.0]),
            Self::Bottom => ([u0, 1.0], [span, 0.0], [0.0, -1.0]),
            Self::Left => ([u0, 0.0], [0.0, 1.0], [span, 0.0]),
            Self::Right => ([u0, 1.0], [0.0, -1.0], [span, 0.0]),
        };
        UvMap {
            origin,
            along_s,
            along_t,
        }
    }
}

/// Appends the quads of a frame around `bounds` at `scale` to `out`
pub fn frame(bounds: Rectangle, scale: f32, spec: &FrameSpec, inks: Inks, out: &mut Vec<Quad>) {
    let o = spec.overhang;
    let (x0, y0) = (bounds.x - o, bounds.y - o);
    let (x3, y3) = (bounds.x + bounds.width + o, bounds.y + bounds.height + o);
    // Small frames crop their corners so opposite corners meet in the middle
    let cx = spec.corner.min((x3 - x0) / 2.0).max(0.0);
    let cy = spec.corner.min((y3 - y0) / 2.0).max(0.0);
    let gx = [x0, x0 + cx, x3 - cx, x3].map(|x| snap(x, scale));
    let gy = [y0, y0 + cy, y3 - cy, y3].map(|y| snap(y, scale));
    let (fx, fy) = if spec.corner > 0.0 {
        (cx / spec.corner, cy / spec.corner)
    } else {
        (0.0, 0.0)
    };
    let corners = [
        (
            PixelRect::new(gx[0], gy[0], gx[1], gy[1]),
            [0.0, 0.0],
            fx,
            fy,
        ),
        (
            PixelRect::new(gx[2], gy[0], gx[3], gy[1]),
            [fx, 0.0],
            -fx,
            fy,
        ),
        (
            PixelRect::new(gx[0], gy[2], gx[1], gy[3]),
            [0.0, fy],
            fx,
            -fy,
        ),
        (
            PixelRect::new(gx[2], gy[2], gx[3], gy[3]),
            [fx, fy],
            -fx,
            -fy,
        ),
    ];
    for (rect, origin, s, t) in corners {
        let uv = UvMap {
            origin,
            along_s: [s, 0.0],
            along_t: [0.0, t],
        };
        if !rect.is_empty() {
            out.push(Quad::new(rect, spec.corner_sprite, uv, inks));
        }
    }

    let t = spec.thickness;
    let (x, y) = (bounds.x, bounds.y);
    let (right, bottom) = (x + bounds.width, y + bounds.height);
    let rows = [
        (Side::Top, snap(y, scale), snap(y + t, scale)),
        (Side::Bottom, snap(bottom - t, scale), snap(bottom, scale)),
    ];
    for (side, top, low) in rows {
        tiles(x0 + cx, x3 - cx, spec.period, scale, |tile| {
            let rect = PixelRect::new(tile.from, top, tile.to, low);
            out.push(Quad::new(
                rect,
                spec.edge_sprite,
                side.uv(tile.u0, tile.u1),
                inks,
            ));
        });
    }
    let columns = [
        (Side::Left, snap(x, scale), snap(x + t, scale)),
        (Side::Right, snap(right - t, scale), snap(right, scale)),
    ];
    for (side, left, high) in columns {
        tiles(y0 + cy, y3 - cy, spec.period, scale, |tile| {
            let rect = PixelRect::new(left, tile.from, high, tile.to);
            out.push(Quad::new(
                rect,
                spec.edge_sprite,
                side.uv(tile.u0, tile.u1),
                inks,
            ));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Color;
    use std::collections::HashMap;

    const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

    // Snapped coordinates are whole numbers far inside the i32 range
    #[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
    fn whole(value: f32) -> i32 {
        value as i32
    }

    fn quads(bounds: Rectangle, scale: f32, game: Game) -> Vec<Quad> {
        let mut out = Vec::new();
        frame(
            bounds,
            scale,
            &FrameSpec::new(game),
            Inks::solid(Color::WHITE),
            &mut out,
        );
        out
    }

    /// Physical pixels covered by each quad, with their cover counts
    fn coverage(quads: &[Quad]) -> HashMap<(i32, i32), u8> {
        let mut counts = HashMap::new();
        for quad in quads {
            let r = quad.rect;
            for py in whole(r.y0)..whole(r.y1) {
                for px in whole(r.x0)..whole(r.x1) {
                    let count = counts.entry((px, py)).or_insert(0_u8);
                    *count = count.saturating_add(1);
                }
            }
        }
        counts
    }

    /// Whether a pixel lies in a corner box or an edge strip, from the
    /// snapped grid lines and strip depths
    fn expected(bounds: Rectangle, scale: f32, spec: &FrameSpec) -> impl Fn(i32, i32) -> bool {
        let o = spec.overhang;
        let s = |v: f32| whole(snap(v, scale));
        let (x0, y0) = (bounds.x - o, bounds.y - o);
        let (x3, y3) = (bounds.x + bounds.width + o, bounds.y + bounds.height + o);
        let gx = [s(x0), s(x0 + spec.corner), s(x3 - spec.corner), s(x3)];
        let gy = [s(y0), s(y0 + spec.corner), s(y3 - spec.corner), s(y3)];
        let t = spec.thickness;
        let top = s(bounds.y)..s(bounds.y + t);
        let bottom = s(bounds.y + bounds.height - t)..s(bounds.y + bounds.height);
        let left = s(bounds.x)..s(bounds.x + t);
        let right = s(bounds.x + bounds.width - t)..s(bounds.x + bounds.width);
        move |px, py| {
            let corner_x = (gx[0]..gx[1]).contains(&px) || (gx[2]..gx[3]).contains(&px);
            let corner_y = (gy[0]..gy[1]).contains(&py) || (gy[2]..gy[3]).contains(&py);
            let between_x = (gx[1]..gx[2]).contains(&px);
            let between_y = (gy[1]..gy[2]).contains(&py);
            (corner_x && corner_y)
                || (between_x && (top.contains(&py) || bottom.contains(&py)))
                || (between_y && (left.contains(&px) || right.contains(&px)))
        }
    }

    #[test]
    fn frames_tile_without_gaps_or_overlaps_at_every_scale() {
        let panels = [
            Rectangle::new(iced::Point::new(10.3, 7.6), iced::Size::new(392.0, 517.4)),
            Rectangle::new(iced::Point::new(0.0, 0.0), iced::Size::new(240.0, 96.0)),
            Rectangle::new(iced::Point::new(33.5, 12.25), iced::Size::new(360.0, 181.0)),
        ];
        for game in [Game::Poe1, Game::Poe2] {
            let spec = FrameSpec::new(game);
            for bounds in panels {
                for scale in SCALES {
                    let quads = quads(bounds, scale, game);
                    for quad in &quads {
                        let r = quad.rect;
                        assert!(!r.is_empty(), "{game:?} {scale}: empty quad {r:?}");
                        for edge in [r.x0, r.y0, r.x1, r.y1] {
                            assert!(edge.fract().abs() < f32::EPSILON, "unsnapped {r:?}");
                        }
                    }
                    let counts = coverage(&quads);
                    let inside = expected(bounds, scale, &spec);
                    for (&(px, py), &count) in &counts {
                        assert_eq!(count, 1, "{game:?} {scale}: overlap at ({px}, {py})");
                        assert!(inside(px, py), "{game:?} {scale}: stray pixel ({px}, {py})");
                    }
                    let (outer, s) = (spec.outer(bounds), |v: f32| whole(snap(v, scale)));
                    for py in s(outer.y)..s(outer.y + outer.height) {
                        for px in s(outer.x)..s(outer.x + outer.width) {
                            if inside(px, py) {
                                assert!(
                                    counts.contains_key(&(px, py)),
                                    "{game:?} {scale}: gap at ({px}, {py})"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn edge_tiles_continue_the_dot_chain_and_stay_centred() {
        for scale in SCALES {
            let mut spans = Vec::new();
            tiles(34.0, 358.0, 9.0, scale, |tile| spans.push(tile));
            assert_eq!(spans.first().unwrap().from, snap(34.0, scale));
            assert_eq!(spans.last().unwrap().to, snap(358.0, scale));
            for pair in spans.windows(2) {
                assert_eq!(pair[0].to, pair[1].from);
                assert!((pair[0].u1 - 1.0).abs() < 1e-4);
                assert!(pair[1].u0.abs() < 1e-4);
            }
            // Centred phase: the partial tiles at both ends are equal
            let (first, last) = (spans[0], spans[spans.len() - 1]);
            assert!(((1.0 - first.u0) - last.u1).abs() < 1e-4);
        }
    }

    #[test]
    fn small_frames_crop_their_corners_instead_of_overlapping() {
        let bounds = Rectangle::new(iced::Point::ORIGIN, iced::Size::new(30.0, 30.0));
        for scale in SCALES {
            let quads = quads(bounds, scale, Game::Poe1);
            assert_eq!(quads.len(), 4, "only corners fit");
            assert!(coverage(&quads).values().all(|&count| count == 1));
        }
    }
}
