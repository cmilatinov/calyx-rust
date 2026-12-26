//! PROTOTYPE (#610): who hit whom with what. The hit markers, the damage
//! numbers, the kill feed and the table at the end of a match read it.

use super::guns::Gun;
use super::loadout::Ability;
use super::logic::Reaction;
use super::{are_enemies, hull_center};
use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use nalgebra_glm::Vec3;

/// How long a hit shows, in seconds.
pub(crate) const MARK_LIFETIME: f32 = 0.9;
/// How long the kill feed shows a knockout, in seconds.
pub(crate) const NOTE_LIFETIME: f32 = 5.0;
/// Small hits on one tank this close together count up in one number, in
/// seconds.
const MERGE_WITHIN: f32 = 0.35;
/// A knockout this long after a hit is still that hit's, in seconds.
const CREDIT_TIME: f32 = 8.0;
/// Percent from which a hit is heavy.
const HEAVY: f32 = 18.0;

/// What a hit was dealt with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    Gun(Gun),
    Ability(Ability),
}

/// Whose hit it is.
#[derive(Clone, Copy)]
pub(crate) struct Attack {
    pub by: GameObjectRef,
    pub cause: Cause,
    /// Whether it went back at its shooter off a perfect dodge.
    pub perfect: bool,
}

impl Attack {
    pub fn new(scene: &Scene, by: GameObject, cause: Cause) -> Self {
        Self {
            by: GameObjectRef::new(scene.uuid(by)),
            cause,
            perfect: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkKind {
    Hit,
    Heavy,
    Perfect,
    Knockout,
    Blocked,
}

/// A hit the tank landed, for its player's HUD.
#[derive(Clone, Copy)]
pub(crate) struct Mark {
    pub target: GameObjectRef,
    /// Where the target was.
    pub position: Vec3,
    pub damage: f32,
    pub kind: MarkKind,
    pub age: f32,
}

/// How a tank was last knocked out.
#[derive(Clone, Copy)]
pub(crate) struct KnockoutNote {
    /// None when it drove out by itself.
    pub by: Option<(GameObjectRef, Cause)>,
    pub age: f32,
}

/// PROTOTYPE (#610). What a tank dealt and took this match. A tank gets it
/// with the first hit it is part of.
#[component(uuid = "4e0c1b52-7f0d-4a55-9a55-2f0f3a4b8d17", hooks(Update))]
#[derive(Clone, Default)]
#[reflect_attr(name = "Tally (prototype)")]
#[serde(default)]
pub struct ComponentTally {
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) knockouts: u32,
    /// Percent it added to its enemies' meters.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) damage: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) marks: Vec<Mark>,
    /// The last hit it took from an enemy, and how long ago.
    #[serde(skip)]
    #[reflect_skip]
    last_hit: Option<(Attack, f32)>,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) note: Option<KnockoutNote>,
}

impl ComponentTally {
    fn tick(&mut self, dt: f32) {
        for mark in &mut self.marks {
            mark.age += dt;
        }
        self.marks.retain(|mark| mark.age < MARK_LIFETIME);
        if let Some((_, age)) = &mut self.last_hit {
            *age += dt;
        }
        self.last_hit = self.last_hit.filter(|(_, age)| *age < CREDIT_TIME);
        if let Some(note) = &mut self.note {
            note.age += dt;
        }
        self.note = self.note.filter(|note| note.age < NOTE_LIFETIME);
    }

    fn mark(&mut self, new: Mark) {
        let merged = self.marks.iter_mut().find(|mark| {
            mark.kind == MarkKind::Hit
                && new.kind == MarkKind::Hit
                && mark.target.id() == new.target.id()
                && mark.age < MERGE_WITHIN
        });
        match merged {
            Some(mark) => {
                mark.damage += new.damage;
                mark.age = 0.0;
                mark.position = new.position;
            }
            None => self.marks.push(new),
        }
    }
}

impl ComponentUpdate for ComponentTally {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let scene = ctx.scene;
        let dt = resources.time.delta_time().max(0.0);
        let _ = this.write(scene, |tally| tally.tick(dt));
    }
}

fn write<R>(
    scene: &mut Scene,
    tank: GameObject,
    change: impl FnOnce(&mut ComponentTally) -> R,
) -> Option<R> {
    if !scene.has::<ComponentTally>(tank) {
        scene.add_component(tank, ComponentTally::default());
    }
    scene.write_component::<ComponentTally, _>(tank, change)
}

fn read(scene: &Scene, tank: GameObject) -> ComponentTally {
    scene
        .read_component::<ComponentTally, _, _>(tank, Clone::clone)
        .unwrap_or_default()
}

/// Notes a hit of `damage` percent on `target`, which did `reaction`.
pub(super) fn record_hit(
    scene: &mut Scene,
    target: GameObject,
    attack: Attack,
    damage: f32,
    reaction: Reaction,
) {
    let Some(by) = attack.by.game_object(scene) else {
        return;
    };
    if reaction == Reaction::Ignored || !are_enemies(scene, by, target) {
        return;
    }
    let blocked = reaction == Reaction::Blocked;
    let kind = match reaction {
        Reaction::Blocked => MarkKind::Blocked,
        _ if attack.perfect => MarkKind::Perfect,
        _ if damage >= HEAVY => MarkKind::Heavy,
        _ => MarkKind::Hit,
    };
    let mark = Mark {
        target: GameObjectRef::new(scene.uuid(target)),
        position: hull_center(scene, target),
        damage: if blocked { 0.0 } else { damage },
        kind,
        age: 0.0,
    };
    write(scene, by, |tally| {
        tally.damage += mark.damage;
        tally.mark(mark);
    });
    if !blocked {
        write(scene, target, |tally| tally.last_hit = Some((attack, 0.0)));
    }
}

/// Adds the damage of a wall `tank` was knocked into to whoever hit it last.
pub(super) fn record_slam(scene: &mut Scene, tank: GameObject, damage: f32) {
    let by = last_attack(scene, tank).and_then(|attack| attack.by.game_object(scene));
    if let Some(by) = by {
        write(scene, by, |tally| tally.damage += damage);
    }
}

/// Notes that `tank` was knocked out, by whoever hit it last if that was
/// not long ago.
pub(super) fn record_knockout(scene: &mut Scene, tank: GameObject) {
    let attack = last_attack(scene, tank);
    write(scene, tank, |tally| {
        tally.last_hit = None;
        tally.note = Some(KnockoutNote {
            by: attack.map(|attack| (attack.by, attack.cause)),
            age: 0.0,
        });
    });
    let mark = Mark {
        target: GameObjectRef::new(scene.uuid(tank)),
        position: hull_center(scene, tank),
        damage: 0.0,
        kind: MarkKind::Knockout,
        age: 0.0,
    };
    if let Some(by) = attack.and_then(|attack| attack.by.game_object(scene)) {
        write(scene, by, |tally| {
            tally.knockouts += 1;
            tally.mark(mark);
        });
    }
}

/// The last hit `tank` took, while a knockout would still be that hit's.
pub(super) fn last_attack(scene: &Scene, tank: GameObject) -> Option<Attack> {
    read(scene, tank).last_hit.map(|(attack, _)| attack)
}

/// Forgets everything `tank` dealt and took.
pub(super) fn reset(scene: &mut Scene, tank: GameObject) {
    let _ = scene.write_component::<ComponentTally, _>(tank, |tally| *tally = Default::default());
}

/// `tank`'s tally so far.
pub(crate) fn of(scene: &Scene, tank: GameObject) -> ComponentTally {
    read(scene, tank)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poise::{ComponentKnockout, Hit};

    fn tank(scene: &mut Scene, team: u32) -> GameObject {
        let tank = scene.create(None, None);
        scene.add_component(
            tank,
            ComponentKnockout {
                team,
                ..Default::default()
            },
        );
        tank
    }

    #[test]
    fn a_knockout_goes_to_the_last_enemy_that_hit() {
        let mut scene = calyx_engine::test_support::test_scene();
        let (blue, red) = (tank(&mut scene, 1), tank(&mut scene, 2));
        let attack = Attack::new(&scene, blue, Cause::Gun(Gun::Rifle));
        let hit = Hit {
            damage: 6.0,
            attack: Some(attack),
            ..Default::default()
        };
        crate::poise::strike(&mut scene, red, hit);
        crate::poise::strike(&mut scene, red, hit);
        // Two small hits at once are one number.
        assert_eq!(of(&scene, blue).marks.len(), 1);
        assert_eq!(of(&scene, blue).marks[0].damage, 12.0);
        record_knockout(&mut scene, red);
        assert_eq!(of(&scene, blue).knockouts, 1);
        assert!(of(&scene, red).note.unwrap().by.is_some());
        // Nobody hit it since: it drove out by itself.
        record_knockout(&mut scene, red);
        assert_eq!(of(&scene, blue).knockouts, 1);
        assert!(of(&scene, red).note.unwrap().by.is_none());
    }
}
