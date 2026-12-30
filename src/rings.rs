//! Growth rings: one ring per block a payment needs on top of it before it is final.
//! Rings fill in lichen as blocks are built; slightly uneven, like a tree's.
use crate::style::{LICHEN, PAPER};
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Point, Rectangle, Renderer, Theme, mouse};

pub struct Rings {
    /// Blocks built on the payment so far.
    pub depth: u64,
    /// Blocks it needs to be final.
    pub needed: u64,
}

/// `depth` of `needed` blocks as steps of at most 16, the last taken only with the last block.
pub fn steps(depth: u64, needed: u64) -> (u64, u64) {
    let needed = needed.max(1);
    let all = needed.min(16);
    (depth.min(needed) * all / needed, all)
}

/// A closed ring of radius `r`, its edge moved in and out by up to `amp` so no two look
/// alike; `amp` stays below half the gap, so rings never cross.
fn ring(center: Point, r: f32, amp: f32, seed: f32) -> Path {
    Path::new(|b| {
        const STEPS: usize = 120;
        for i in 0..=STEPS {
            let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
            let d = r + amp * (0.6 * (3.0 * a + seed).sin() + 0.4 * (5.0 * a + seed * 1.7).cos());
            let p = Point::new(center.x + d * a.cos(), center.y + d * a.sin());
            if i == 0 {
                b.move_to(p);
            } else {
                b.line_to(p);
            }
        }
        b.close();
    })
}

impl<Message> canvas::Program<Message> for Rings {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let center = frame.center();
        let (depth, needed) = steps(self.depth, self.needed);
        let outer = bounds.width.min(bounds.height) / 2.0 - 6.0;
        let step = (outer - 8.0) / needed as f32;
        frame.fill(&Path::circle(center, 5.0), LICHEN);
        for i in 0..needed {
            let r = 8.0 + step * (i as f32 + 1.0);
            let grown = i < depth;
            let stroke = match grown {
                true => Stroke::default()
                    .with_color(LICHEN)
                    .with_width((step * 0.4).max(2.0)),
                false => Stroke::default()
                    .with_color(PAPER.scale_alpha(0.22))
                    .with_width(1.5),
            };
            frame.stroke(&ring(center, r, step * 0.22, i as f32 * 2.3), stroke);
        }
        vec![frame.into_geometry()]
    }
}
