use uuid::Uuid;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionType {
    GameObject,
    Asset,
    AnimationNode(Uuid),
    AnimationTransition(Uuid),
    #[default]
    None,
}

/// What the user selected: one or more things of one type. The first one is the main
/// one. The inspector shows it, and the gizmo and the outline of the scene view are on it.
#[derive(Default, Debug)]
pub struct Selection {
    ty: SelectionType,
    ids: Vec<Uuid>,
}

impl Selection {
    pub fn none() -> Self {
        Default::default()
    }

    pub fn from_id(ty: SelectionType, id: Uuid) -> Self {
        Self { ty, ids: vec![id] }
    }

    /// The things with the ids of `iter`, each once, and nothing without any.
    pub fn from_iter(ty: SelectionType, iter: impl Iterator<Item = Uuid>) -> Self {
        let mut ids = Vec::new();
        for id in iter {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return Self::none();
        }
        Self { ty, ids }
    }

    pub fn is(&self, ty: SelectionType) -> bool {
        self.ty == ty
    }

    pub fn contains(&self, ty: SelectionType, id: Uuid) -> bool {
        self.is(ty) && self.ids.contains(&id)
    }

    /// The ids, that of the main thing first.
    pub fn iter<'a>(&'a self) -> impl Iterator<Item = Uuid> + 'a {
        self.ids.iter().copied()
    }

    /// The main thing, if the selection is of type `ty`.
    pub fn first(&self, ty: SelectionType) -> Option<Uuid> {
        self.ids.first().copied().filter(|_| self.is(ty))
    }

    pub fn ty(&self) -> SelectionType {
        self.ty
    }
}
