//! Rasterises an SVG source into one coverage mask per ink
use color_eyre::eyre::{ContextCompat, Result, WrapErr};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{Options, Resolvers, Tree},
};

/// A class of SVG elements that renders into one atlas channel
///
/// The renderer tints `hi` with the highlight colour and `lo` with the base
/// colour, so one mask serves every game and rarity
#[derive(Clone, Copy, Debug)]
enum Ink {
    Hi,
    Lo,
}

impl Ink {
    /// A style sheet that hides every element of the other ink
    const fn isolate(self) -> &'static str {
        match self {
            Self::Hi => ".lo { display: none }",
            Self::Lo => ".hi { display: none }",
        }
    }
}

/// Coverage of one sprite at the atlas scale, row by row
#[derive(Debug)]
pub(super) struct Masks {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) hi: Vec<u8>,
    pub(super) lo: Vec<u8>,
}

impl Masks {
    /// The `hi` and `lo` coverage of one texel
    pub(super) fn texel(&self, x: u32, y: u32) -> (u8, u8) {
        let index = usize::try_from(y.saturating_mul(self.width).saturating_add(x)).ok();
        let read = |mask: &[u8]| index.and_then(|index| mask.get(index)).copied();
        (read(&self.hi).unwrap_or(0), read(&self.lo).unwrap_or(0))
    }
}

/// Renders `svg` at `scale` texels per SVG user unit
///
/// # Errors
///
/// Fails when the SVG does not parse or has an empty size
pub(super) fn rasterize(svg: &str, scale: u16) -> Result<Masks> {
    let (width, height, hi) = render(svg, scale, Ink::Hi)?;
    let (_, _, lo) = render(svg, scale, Ink::Lo)?;
    Ok(Masks {
        width,
        height,
        hi,
        lo,
    })
}

fn render(svg: &str, scale: u16, ink: Ink) -> Result<(u32, u32, Vec<u8>)> {
    let options = Options {
        style_sheet: Some(ink.isolate().to_owned()),
        ..Options::default()
    };
    let tree = Tree::from_str(svg, &options, &Resolvers::default()).wrap_err("parsing SVG")?;
    let size = tree.size().to_int_size();
    let width = size.width().saturating_mul(u32::from(scale));
    let height = size.height().saturating_mul(u32::from(scale));
    let mut pixmap = Pixmap::new(width, height).wrap_err("SVG has an empty size")?;
    let factor = f32::from(scale);
    resvg::render(
        &tree,
        Transform::from_scale(factor, factor),
        &mut pixmap.as_mut(),
    );
    let coverage = pixmap.pixels().iter().map(|pixel| pixel.alpha()).collect();
    Ok((width, height, coverage))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="1">
        <rect class="hi" width="1" height="1" fill="#fff"/>
        <rect class="lo" x="1" width="1" height="1" fill="#fff"/>
    </svg>"##;

    #[test]
    fn each_ink_renders_into_its_own_mask() {
        let masks = rasterize(SVG, 2).unwrap();
        assert_eq!((masks.width, masks.height), (4, 2));
        assert_eq!(masks.texel(0, 0), (255, 0));
        assert_eq!(masks.texel(3, 1), (0, 255));
    }
}
