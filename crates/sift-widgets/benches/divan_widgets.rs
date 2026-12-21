//! Local wall-clock benchmarks for the CPU side of drawing a textured panel
//!
//! A full panel is one frame and three separators: the pixel-snapped quads
//! and their encoded GPU instances, which is all `prepare` computes before
//! one buffer write per primitive.

use divan::{Bencher, black_box};
use iced::{Color, Point, Rectangle, Size};
use sift_game::Game;
use sift_widgets::{
    geometry::{FrameSpec, Inks, SeparatorSpec, frame, scaled, separator},
    ornament::encode,
};

fn main() {
    divan::main();
}

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

#[divan::bench(args = SCALES)]
fn prepare_full_panel(bencher: Bencher<'_, '_>, scale: f32) {
    let game = Game::Poe1;
    let frame_spec = FrameSpec::new(game);
    let separator_spec = SeparatorSpec::new(game);
    let card = Rectangle::new(Point::new(40.0, 60.0), Size::new(392.0, 520.0));
    let inks = Inks {
        highlight: Color::from_rgb8(0xcf, 0xa9, 0x5e),
        base: Color::from_rgb8(0x6e, 0x5a, 0x38),
    };
    let rules: Vec<_> = [140.0, 220.0, 400.0]
        .into_iter()
        .map(|y| Rectangle::new(Point::new(64.0, y), Size::new(344.0, 12.0)))
        .collect();
    let mut quads = Vec::new();
    let mut bytes = Vec::new();
    bencher.bench_local(|| {
        quads.clear();
        bytes.clear();
        frame(black_box(card), scale, &frame_spec, inks, &mut quads);
        encode(&quads, scaled(card.expand(7.0), scale), &mut bytes);
        for &rule in &rules {
            quads.clear();
            separator(
                black_box(rule),
                scale,
                &separator_spec,
                inks.base,
                &mut quads,
            );
            encode(&quads, scaled(rule.expand(13.0), scale), &mut bytes);
        }
        black_box(bytes.len())
    });
}
