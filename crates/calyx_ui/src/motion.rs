//! Where elements come from as they enter the HUD, where they go as they leave
//! it, and how they slide to a new place.

use super::element::Element;
use super::geometry::UiPoint;
use super::transition::Transition;

/// How an element looks just outside the HUD, and how it gets from there to its
/// place or back. It covers everything inside the element.
///
/// ```ignore
/// let pop = Motion::new(Transition::new(0.2, Easing::EaseOut))
///     .opacity(0.0)
///     .scale(0.9)
///     .offset(UiPoint::new(0.0, 16.0));
/// panel().id("toast").enter(pop).leave(pop)
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub transition: Transition,
    /// Multiplies the opacity of the element and of what is inside it.
    pub opacity: f32,
    /// Multiplies the size of the element around its middle.
    pub scale: f32,
    /// How far from its place the element is.
    pub offset: UiPoint,
}

impl Motion {
    /// A motion that changes nothing until one of the other methods is called.
    pub const fn new(transition: Transition) -> Self {
        Self {
            transition,
            opacity: 1.0,
            scale: 1.0,
            offset: UiPoint::ZERO,
        }
    }

    pub const fn opacity(mut self, value: f32) -> Self {
        self.opacity = value;
        self
    }

    pub const fn scale(mut self, value: f32) -> Self {
        self.scale = value;
        self
    }

    pub const fn offset(mut self, value: UiPoint) -> Self {
        self.offset = value;
        self
    }
}

/// The animations an element has turned on.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ElementMotion {
    pub(super) enter: Option<Motion>,
    pub(super) leave: Option<Motion>,
    pub(super) movement: Option<Transition>,
    /// Whether the element is at rest when it appears, also when it was still
    /// leaving.
    pub(super) settled: bool,
}

impl Element {
    /// Brings the element in with `motion` when it appears in the HUD. It needs
    /// an id. It takes input at its place from the first frame.
    ///
    /// On the content of a [`tooltip`](Element::tooltip), it moves the whole
    /// tooltip.
    pub fn enter(mut self, motion: Motion) -> Self {
        self.motion.get_or_insert_default().enter = Some(motion);
        self
    }

    /// Takes the element out with `motion` when the game no longer builds it. It
    /// needs an id. What is on screen meanwhile is a picture of its last frame,
    /// which takes no input.
    ///
    /// On the content of a [`tooltip`](Element::tooltip), it moves the whole
    /// tooltip.
    pub fn leave(mut self, motion: Motion) -> Self {
        self.motion.get_or_insert_default().leave = Some(motion);
        self
    }

    /// Slides the element to its new place when the layout moves it. It needs an
    /// id. It takes input at the new place at once, and has its new size at once.
    ///
    /// ```ignore
    /// column().children(players.iter().map(|player| {
    ///     player_row(player)
    ///         .id(format!("player-{}", player.id))
    ///         .movement(Transition::new(0.3, Easing::EaseInOut))
    /// }))
    /// ```
    pub fn movement(mut self, transition: Transition) -> Self {
        self.motion.get_or_insert_default().movement = Some(transition);
        self
    }
}
