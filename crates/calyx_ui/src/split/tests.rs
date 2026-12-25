use crate::tests::{pointer, viewport};
use crate::*;

struct Harness {
    runtime: UiRuntime,
    shares: Vec<f32>,
    mins: Vec<f32>,
    vertical: bool,
    size: UiSize,
    theme: Theme,
}

impl Harness {
    fn new(shares: &[f32], mins: &[f32]) -> Self {
        Self {
            runtime: UiRuntime::default(),
            shares: shares.to_vec(),
            mins: mins.to_vec(),
            vertical: false,
            size: UiSize::new(410.0, 100.0),
            theme: Theme::default(),
        }
    }

    /// Runs a frame and stores the shares it reports, as a game does.
    fn frame(&mut self, input: UiInput) -> UiFrame {
        let mut split = if self.vertical {
            Split::column("split")
        } else {
            Split::row("split")
        };
        for (index, (share, min)) in self.shares.iter().zip(&self.mins).enumerate() {
            split = split.pane(*share, *min, column().id(format!("pane-{index}")));
        }
        let frame = self.runtime.frame(
            &split.build().gap(10.0),
            &UiContext::default(),
            viewport(self.size.width, self.size.height),
            input,
            &self.theme,
        );
        if let Some(shares) = frame.split("split") {
            self.shares = shares.to_vec();
        }
        frame
    }

    /// The start and the end of each pane along the split.
    fn panes(&mut self) -> Vec<(f32, f32)> {
        let frame = self.frame(UiInput::default());
        let pane = |index: usize| {
            let node = frame.layout.find(&format!("pane-{index}").into()).unwrap();
            let rect = node.rect;
            if self.vertical {
                (rect.min.y, rect.max.y)
            } else {
                (rect.min.x, rect.max.x)
            }
        };
        (0..self.shares.len()).map(pane).collect()
    }
}

#[test]
fn panes_get_their_shares_of_what_the_lines_leave() {
    let mut harness = Harness::new(&[1.0, 3.0], &[0.0, 0.0]);
    assert_eq!(harness.panes(), [(0.0, 100.0), (110.0, 410.0)]);
    harness.vertical = true;
    harness.size = UiSize::new(100.0, 410.0);
    assert_eq!(harness.panes(), [(0.0, 100.0), (110.0, 410.0)]);
    let mut three = Harness::new(&[0.0, 0.0, 0.0], &[0.0; 3]);
    three.size.width = 320.0;
    assert_eq!(
        three.panes(),
        [(0.0, 100.0), (110.0, 210.0), (220.0, 320.0)]
    );
}

#[test]
fn a_minimum_takes_from_the_others() {
    let mut harness = Harness::new(&[0.1, 0.45, 0.45], &[100.0, 0.0, 0.0]);
    harness.size.width = 520.0;
    let expected = [(0.0, 100.0), (110.0, 310.0), (320.0, 520.0)];
    assert_eq!(harness.panes(), expected);
}

#[test]
fn a_split_too_small_for_its_minimums_shrinks_them_in_proportion() {
    let mut harness = Harness::new(&[0.5, 0.5], &[600.0, 200.0]);
    assert_eq!(harness.panes(), [(0.0, 300.0), (310.0, 410.0)]);
    // There is nothing to drag, and the shares stay for when there is room again.
    harness.frame(pointer(305.0, 50.0, true));
    assert_eq!(
        harness.frame(pointer(200.0, 50.0, true)).split("split"),
        None
    );
    harness.frame(pointer(200.0, 50.0, false));
    harness.size.width = 2_010.0;
    assert_eq!(harness.panes(), [(0.0, 1_000.0), (1_010.0, 2_010.0)]);
    harness.size.width = 0.0;
    harness.panes();
}

#[test]
fn a_dragged_line_stays_under_the_pointer_within_the_minimums() {
    let mut harness = Harness::new(&[1.0, 1.0], &[50.0, 80.0]);
    harness.frame(pointer(203.0, 50.0, false));
    let pressed = harness.frame(pointer(203.0, 50.0, true));
    assert_eq!(pressed.split("split"), None);
    let moved = harness.frame(pointer(153.0, 400.0, true));
    assert_eq!(moved.split("split"), Some([0.375, 0.625].as_slice()));
    let events = moved.hud_events();
    assert_eq!(events.splits[&"split".into()], [0.375, 0.625]);
    assert_eq!(
        harness.frame(pointer(153.0, 50.0, true)).split("split"),
        None
    );
    assert_eq!(harness.panes()[0], (0.0, 150.0));

    harness.frame(pointer(153.0, 50.0, true));
    harness.frame(pointer(-500.0, 50.0, true));
    assert_eq!(harness.shares, [0.125, 0.875]);
    harness.frame(pointer(900.0, 50.0, true));
    assert_eq!(harness.shares, [0.8, 0.2]);
    // Movement that comes with the release counts, and none after it.
    harness.frame(pointer(203.0, 50.0, false));
    assert_eq!(harness.shares, [0.5, 0.5]);
    harness.frame(pointer(100.0, 50.0, false));
    assert_eq!(harness.shares, [0.5, 0.5]);
}

#[test]
fn a_line_moves_only_the_panes_beside_it() {
    let mut harness = Harness::new(&[1.0, 1.0, 2.0], &[0.0; 3]);
    harness.size.width = 420.0;
    harness.frame(pointer(215.0, 5.0, false));
    harness.frame(pointer(215.0, 5.0, true));
    harness.frame(pointer(265.0, 5.0, true));
    let expected = [(0.0, 100.0), (110.0, 260.0), (270.0, 420.0)];
    assert_eq!(harness.panes(), expected);
}

#[test]
fn a_line_is_dragged_in_a_scaled_hud() {
    let mut harness = Harness::new(&[1.0, 1.0], &[0.0, 0.0]);
    harness.theme = Theme::default().scaled_to(UiSize::new(205.0, 50.0), 0.1);
    // The gap is 20 points wide and the panes 195 each.
    harness.frame(pointer(205.0, 50.0, false));
    harness.frame(pointer(205.0, 50.0, true));
    harness.frame(pointer(108.0, 50.0, true));
    let expected = (195.0 - 97.0) / 390.0;
    assert!(
        (harness.shares[0] - expected).abs() < 0.001,
        "{:?}",
        harness.shares
    );
}

#[test]
fn the_line_is_thin_and_lights_up_under_the_pointer() {
    let mut harness = Harness::new(&[1.0, 1.0], &[0.0, 0.0]);
    let line = |frame: &UiFrame, color: UiColor| {
        let mut fills = frame.paint_commands.iter();
        fills.find_map(|command| match command {
            PaintCommand::FillRect {
                rect, color: fill, ..
            } if *fill == color => Some(*rect),
            _ => None,
        })
    };
    let colors = harness.theme.colors;
    let resting = harness.frame(UiInput::default());
    let rect = line(&resting, colors.border).expect("a line");
    assert_eq!(
        (rect.min.x, rect.width(), rect.height()),
        (204.0, 1.0, 100.0)
    );
    let lit = harness.frame(pointer(201.0, 50.0, false));
    let rect = line(&lit, colors.primary.color).expect("a lit line");
    assert_eq!((rect.min.x, rect.width()), (203.0, 3.0));
}

#[test]
fn a_line_shows_a_resize_cursor_also_while_it_is_dragged() {
    let mut harness = Harness::new(&[1.0, 1.0], &[50.0, 50.0]);
    let resize = Some(UiCursor::ResizeHorizontal);
    assert_eq!(harness.frame(pointer(50.0, 50.0, false)).cursor, None);
    assert_eq!(harness.frame(pointer(205.0, 50.0, false)).cursor, resize);
    assert_eq!(harness.frame(pointer(205.0, 50.0, true)).cursor, resize);
    // Past the minimum of the pane, where the line stays behind.
    assert_eq!(harness.frame(pointer(5.0, 50.0, true)).cursor, resize);

    let split = Split::column("split");
    let split = split.pane(1.0, 0.0, column()).pane(1.0, 0.0, column());
    let line = split.build().children.pop().expect("a line");
    assert_eq!(line.cursor, Some(UiCursor::ResizeVertical));
}
