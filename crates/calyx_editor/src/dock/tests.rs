use super::*;

/// A sequence of numbers that is the same in every run.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % end as u64) as usize
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

fn groups(dock: &Dock) -> Vec<Path> {
    let mut found: Vec<Path> = Vec::new();
    for panel in dock.panels() {
        let path = dock.root.find(panel).unwrap();
        if !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

/// Fails unless the node keeps every rule of a dock.
fn check(node: &DockNode, around: Option<Direction>) {
    match node {
        DockNode::Tabs { panels, active } => {
            assert!(!panels.is_empty(), "an empty group stayed");
            assert!(panels.contains(active), "{active:?} is not in its group");
        }
        DockNode::Split {
            direction,
            children,
            shares,
        } => {
            assert_ne!(Some(*direction), around, "a split in one like it");
            assert!(children.len() >= 2, "a split with one child");
            assert_eq!(children.len(), shares.len());
            assert!(shares.iter().all(|share| *share > 0.0), "{shares:?}");
            assert!(
                (shares.iter().sum::<f32>() - 1.0).abs() < 1e-3,
                "{shares:?}"
            );
            for child in children {
                check(child, Some(*direction));
            }
        }
    }
}

fn group_with(dock: &Dock, panel: PanelId) -> (Vec<PanelId>, PanelId) {
    match dock.root.at(&dock.root.find(panel).unwrap()) {
        Some(DockNode::Tabs { panels, active }) => (panels.clone(), *active),
        _ => panic!("{panel:?} is in no group"),
    }
}

fn tab(dock: &Dock, beside: PanelId, index: usize) -> Place {
    let group = dock.root.find(beside).unwrap();
    Place::Tab { group, index }
}

fn beside(dock: &Dock, panel: PanelId, side: Side) -> Place {
    let group = dock.root.find(panel).unwrap();
    Place::Beside { group, side }
}

fn sorted(mut panels: Vec<PanelId>) -> Vec<PanelId> {
    panels.sort_by_key(|panel| *panel as usize);
    panels
}

#[test]
fn random_moves_lose_and_repeat_no_panel_and_leave_no_empty_group() {
    let mut random = Random(884);
    let mut dock = Dock::default_layout();
    let mut open = PanelId::ALL.to_vec();
    for _ in 0..20_000 {
        let panel = random.pick(&PanelId::ALL);
        let group = random.pick(&groups(&dock));
        let side = random.pick(&Side::ALL);
        match random.below(10) {
            0..=2 => {
                let index = random.below(9);
                dock = dock.with_panel_at(panel, &Place::Tab { group, index });
                open.push(panel);
            }
            // The place was no change when the panel is alone there, but it is open.
            3..=5 => {
                dock = dock.with_panel_at(panel, &Place::Beside { group, side });
                open.push(panel);
            }
            6 => {
                dock = dock.with_panel_at(panel, &Place::Edge(side));
                open.push(panel);
            }
            7 => {
                dock.show(panel);
                assert_eq!(group_with(&dock, panel).1, panel);
                open.push(panel);
            }
            _ => {
                dock.close(panel);
                if open.iter().any(|other| *other != panel) {
                    open.retain(|other| *other != panel);
                }
            }
        }
        open = sorted(open);
        open.dedup();
        check(&dock.root, None);
        assert_eq!(sorted(dock.panels()), open);
    }
}

#[test]
fn the_built_in_layouts_keep_the_rules_and_have_every_panel() {
    for dock in [
        Dock::default_layout(),
        Dock::large_scene(),
        Dock::animation(),
    ] {
        check(&dock.root, None);
        assert_eq!(sorted(dock.panels()), PanelId::ALL);
    }
}

#[test]
fn a_tab_moves_before_the_tab_it_is_dropped_at_and_shows() {
    use PanelId::*;
    let dock = Dock::default_layout();
    let moved = dock.with_panel_at(Terminal, &tab(&dock, Viewport, 1));
    assert_eq!(
        group_with(&moved, Viewport),
        (vec![Viewport, Terminal, Game, Animator], Terminal)
    );
    assert_eq!(
        group_with(&moved, Profiler),
        (vec![ContentBrowser, Profiler], ContentBrowser)
    );

    let reordered = dock.with_panel_at(Viewport, &tab(&dock, Viewport, 2));
    assert_eq!(
        group_with(&reordered, Viewport),
        (vec![Game, Animator, Viewport], Viewport)
    );
}

#[test]
fn a_tab_at_the_edge_of_a_group_takes_half_of_it() {
    use PanelId::*;
    let dock = Dock::default_layout();
    let moved = dock.with_panel_at(Game, &beside(&dock, Viewport, Side::Right));
    let Some(DockNode::Split {
        direction, shares, ..
    }) = moved.root.at(&[1, 0])
    else {
        panic!("the group did not split");
    };
    assert_eq!((*direction, &shares[..]), (Direction::Row, &[0.5, 0.5][..]));
    assert_eq!(moved.root.find(Game), Some(vec![1, 0, 1]));

    // In a split that goes the same way it becomes one more child.
    let column = dock.with_panel_at(Game, &beside(&dock, Inspector, Side::Left));
    assert_eq!(column.root.find(Game), Some(vec![2]));
    assert_eq!(column.root.find(Inspector), Some(vec![3]));
}

#[test]
fn a_tab_at_the_edge_of_the_window_gets_a_whole_row() {
    let dock = Dock::default_layout();
    let moved = dock.with_panel_at(PanelId::Terminal, &Place::Edge(Side::Bottom));
    assert_eq!(moved.root.find(PanelId::Terminal), Some(vec![1]));
    assert!(matches!(&moved.root,
        DockNode::Split { direction: Direction::Column, shares, .. } if shares[1] == WINDOW_SHARE));
}

#[test]
fn a_panel_alone_in_its_group_stays_when_dropped_on_it() {
    let dock = Dock::default_layout();
    let panel = PanelId::Inspector;
    for side in Side::ALL {
        assert_eq!(dock.with_panel_at(panel, &beside(&dock, panel, side)), dock);
    }
    assert_eq!(dock.with_panel_at(panel, &tab(&dock, panel, 0)), dock);
}

#[test]
fn closing_a_tab_shows_the_next_one_and_the_last_panel_stays() {
    use PanelId::*;
    let mut dock = Dock::default_layout();
    dock.show(Game);
    dock.close(Game);
    assert_eq!(
        group_with(&dock, Viewport),
        (vec![Viewport, Animator], Animator)
    );
    for panel in PanelId::ALL {
        dock.close(panel);
    }
    assert_eq!(dock.panels(), [Profiler]);
}

#[test]
fn a_closed_panel_opens_beside_the_ones_it_is_with_by_default() {
    use PanelId::*;
    let mut dock = Dock::default_layout();
    dock.close(Terminal);
    dock.show(Terminal);
    assert_eq!(
        group_with(&dock, Terminal),
        (vec![ContentBrowser, Profiler, Terminal], Terminal)
    );
    // The inspector is alone by default.
    dock.close(Inspector);
    dock.show(Inspector);
    assert_eq!(group_with(&dock, Inspector).0, [SceneHierarchy, Inspector]);
}

#[test]
fn a_saved_dock_loads_the_same() {
    let mut dock = Dock::animation();
    dock.set_shares(&[], &[0.6, 0.4]);
    dock.show(PanelId::Profiler);
    let text = serde_json::to_string(&dock).unwrap();
    assert_eq!(serde_json::from_str::<Dock>(&text).unwrap(), dock);
}

#[test]
fn a_saved_dock_loads_without_unknown_and_repeated_panels() {
    let text = r#"{"Split":{"direction":"Row","shares":[0.5,0.2,0.3],"children":[
        {"Tabs":{"panels":["Timeline","Viewport"],"active":"Timeline"}},
        {"Tabs":{"panels":["Timeline2"],"active":"Timeline2"}},
        {"Tabs":{"panels":["Viewport","Game"],"active":"Game"}}]}}"#;
    let dock: Dock = serde_json::from_str(text).unwrap();
    check(&dock.root, None);
    assert_eq!(dock.panels(), [PanelId::Viewport, PanelId::Game]);
    assert_eq!(group_with(&dock, PanelId::Viewport).1, PanelId::Viewport);

    let unknown = r#"{"Tabs":{"panels":["Timeline"],"active":"Timeline"}}"#;
    assert!(serde_json::from_str::<Dock>(unknown).is_err());
}
