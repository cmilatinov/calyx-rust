mod component;
mod post_process_effect;
mod reflect_impl;
mod reflect_trait;
mod reflect_type;
mod reflect_value;
mod resource;
mod type_uuid;

extern crate proc_macro;

use proc_macro::TokenStream;

/// Derives type-erased in-place operations from the component's `BlendEffect` implementation.
#[proc_macro_derive(PostProcessEffect)]
pub fn derive_post_process_effect(input: TokenStream) -> TokenStream {
    post_process_effect::derive_post_process_effect(input)
}

/// Declares a scene component: `#[component(uuid = "...", hooks(...), can_disable)]`.
///
/// It derives the component's serialization and reflection, gives it its
/// type UUID, implements `Component` and the hidden storage trait, and
/// registers the hooks it lists (`Start`, `Update`, `Reset`, `Hud`,
/// `Gizmos`), each implemented by hand as its `ComponentStart`, ... trait.
/// `can_disable` lets the scene switch the component off. Reflection helper
/// attributes (`#[reflect(...)]` for further reflected traits,
/// `#[reflect_attr(...)]`, `#[reflect_skip]`) and `#[serde(...)]` go below it.
#[proc_macro_attribute]
pub fn component(args: TokenStream, input: TokenStream) -> TokenStream {
    component::component(args, input)
}

#[proc_macro_derive(TypeUuid, attributes(uuid))]
pub fn derive_type_uuid(input: TokenStream) -> TokenStream {
    type_uuid::derive_type_uuid(input)
}

#[proc_macro_derive(Resource)]
pub fn derive_resource(input: TokenStream) -> TokenStream {
    resource::derive_resource(input)
}

#[proc_macro]
pub fn impl_extern_type_uuid(input: TokenStream) -> TokenStream {
    type_uuid::extern_type_uuid(input)
}

#[proc_macro_derive(Reflect, attributes(reflect, reflect_attr, reflect_skip))]
pub fn derive_reflect(input: TokenStream) -> TokenStream {
    reflect_type::derive_reflect(input)
}

#[proc_macro_attribute]
pub fn reflect_trait(args: TokenStream, input: TokenStream) -> TokenStream {
    reflect_trait::reflect_trait(args, input)
}

#[proc_macro]
pub fn impl_reflect_value(input: TokenStream) -> TokenStream {
    reflect_value::impl_reflect_value(input)
}
