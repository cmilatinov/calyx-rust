//! The component types a [`Scene::query`](crate::scene::Scene::query) reads.

use legion::{Entity, IntoQuery, World};

use crate::component::Component;

/// The components a scene query reads: one component type `T`, or a tuple
/// of up to four, such as `(A, B)`. A query reads the components in place
/// and never writes them; writes go through the scene's write methods.
pub trait SceneQuery {
    /// What the query yields for each object: `&T` for one type, a tuple of
    /// references for a tuple.
    type Item<'a>;

    /// Every entity holding all the query's components, with them, in world
    /// order.
    #[doc(hidden)]
    fn collect(world: &World) -> Vec<(Entity, Self::Item<'_>)>;
}

impl<T: Component + Send + Sync + 'static> SceneQuery for T {
    type Item<'a> = &'a T;

    fn collect(world: &World) -> Vec<(Entity, &T)> {
        <(Entity, &T)>::query()
            .iter(world)
            .map(|(entity, component)| (*entity, component))
            .collect()
    }
}

macro_rules! impl_scene_query {
    ($($name:ident),+) => {
        impl<$($name: Component + Send + Sync + 'static),+> SceneQuery for ($($name,)+) {
            type Item<'a> = ($(&'a $name,)+);

            #[allow(non_snake_case)]
            fn collect(world: &World) -> Vec<(Entity, Self::Item<'_>)> {
                <(Entity, $(&$name,)+)>::query()
                    .iter(world)
                    .map(|(entity, $($name,)+)| (*entity, ($($name,)+)))
                    .collect()
            }
        }
    };
}

impl_scene_query!(A, B);
impl_scene_query!(A, B, C);
impl_scene_query!(A, B, C, D);
