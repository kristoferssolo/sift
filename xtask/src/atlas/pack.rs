//! Shelf packing and gutter fill for the ornament atlas
use crate::atlas::raster::Masks;
use color_eyre::eyre::{Result, ensure};

/// How a sprite's gutter is filled, which decides how it samples at its edges
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wrap {
    /// Repeat the outermost texels, for sprites drawn once
    Clamp,
    /// Continue from the opposite side horizontally, for tiles repeated along
    /// an edge
    RepeatX,
}

/// A sprite's texel rectangle inside the atlas, excluding its gutter
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placement {
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Places sprites left to right in rows of `atlas_width` texels, each
/// surrounded by `gutter` texels; returns the placements and the atlas height
///
/// # Errors
///
/// Fails when a sprite and its gutter are wider than the atlas
pub(super) fn shelve(
    sizes: &[(u32, u32)],
    atlas_width: u32,
    gutter: u32,
) -> Result<(Vec<Placement>, u32)> {
    let pad = gutter.saturating_mul(2);
    let (mut x, mut y, mut row) = (0_u32, 0_u32, 0_u32);
    let mut placements = Vec::with_capacity(sizes.len());
    for &(width, height) in sizes {
        let cell = width.saturating_add(pad);
        ensure!(cell <= atlas_width, "a {width} texel sprite does not fit");
        if x.saturating_add(cell) > atlas_width {
            (x, y, row) = (0, y.saturating_add(row), 0);
        }
        placements.push(Placement {
            x: x.saturating_add(gutter),
            y: y.saturating_add(gutter),
            width,
            height,
        });
        x = x.saturating_add(cell);
        row = row.max(height.saturating_add(pad));
    }
    Ok((placements, y.saturating_add(row)))
}

/// Maps an offset from a sprite's origin, which may fall in the gutter, to a
/// texel of a sprite of `len` texels
fn source(offset: i64, len: i64, repeat: bool) -> i64 {
    let last = len.saturating_sub(1).max(0);
    if repeat {
        offset.checked_rem_euclid(len).unwrap_or(0)
    } else {
        offset.clamp(0, last)
    }
}

/// One sprite ready to be drawn into the atlas
pub(super) struct Cell<'a> {
    pub(super) masks: &'a Masks,
    pub(super) placement: Placement,
    pub(super) wrap: Wrap,
}

/// The RGBA atlas: `hi` coverage in red, `lo` in green, opaque alpha
pub(super) fn compose(cells: &[Cell<'_>], width: u32, height: u32, gutter: u32) -> Vec<u8> {
    let texels = u64::from(width).saturating_mul(u64::from(height));
    let mut rgba = Vec::with_capacity(usize::try_from(texels.saturating_mul(4)).unwrap_or(0));
    let gutter = i64::from(gutter);
    for y in 0..height {
        for x in 0..width {
            let (hi, lo) = cells
                .iter()
                .find_map(|cell| sample(cell, x, y, gutter))
                .unwrap_or((0, 0));
            rgba.extend_from_slice(&[hi, lo, 0, u8::MAX]);
        }
    }
    rgba
}

/// The coverage `cell` puts at atlas texel (`x`, `y`), if the texel lies in
/// the cell or its gutter
fn sample(cell: &Cell<'_>, x: u32, y: u32, gutter: i64) -> Option<(u8, u8)> {
    let p = cell.placement;
    let dx = i64::from(x).saturating_sub(i64::from(p.x));
    let dy = i64::from(y).saturating_sub(i64::from(p.y));
    let (width, height) = (i64::from(p.width), i64::from(p.height));
    let inside = |offset: i64, len: i64| {
        (gutter.saturating_neg()..len.saturating_add(gutter)).contains(&offset)
    };
    if !inside(dx, width) || !inside(dy, height) {
        return None;
    }
    let sx = source(dx, width, cell.wrap == Wrap::RepeatX);
    let sy = source(dy, height, false);
    Some(
        cell.masks
            .texel(u32::try_from(sx).ok()?, u32::try_from(sy).ok()?),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masks(width: u32, height: u32, hi: Vec<u8>) -> Masks {
        let lo = vec![0; hi.len()];
        Masks {
            width,
            height,
            hi,
            lo,
        }
    }

    #[test]
    fn rows_break_when_a_sprite_would_overflow() {
        let (placements, height) = shelve(&[(4, 6), (4, 2), (4, 3)], 16, 1).unwrap();
        let origins: Vec<_> = placements.iter().map(|p| (p.x, p.y)).collect();
        assert_eq!(origins, [(1, 1), (7, 1), (1, 9)]);
        assert_eq!(height, 13);
    }

    #[test]
    fn oversized_sprites_are_rejected() {
        assert!(shelve(&[(15, 1)], 16, 1).is_err());
    }

    #[test]
    fn gutters_clamp_or_wrap() {
        let source = masks(3, 1, vec![10, 20, 30]);
        let placement = Placement {
            x: 1,
            y: 1,
            width: 3,
            height: 1,
        };
        let row = |wrap| {
            let cells = [Cell {
                masks: &source,
                placement,
                wrap,
            }];
            let rgba = compose(&cells, 5, 3, 1);
            // The middle row holds the sprite; read its red channel
            let (texels, _) = rgba.as_chunks::<4>();
            texels
                .iter()
                .skip(5)
                .take(5)
                .map(|t| t[0])
                .collect::<Vec<_>>()
        };
        assert_eq!(row(Wrap::Clamp), [10, 10, 20, 30, 30]);
        assert_eq!(row(Wrap::RepeatX), [30, 10, 20, 30, 10]);
    }
}
