use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::spanned::Spanned;
use syn::{parse_macro_input, Attribute, Data, DeriveInput, Ident, LitStr};
use uuid::Uuid;

use crate::reflect_type;
use crate::type_uuid::type_uuid_impl;

/// The hooks `hooks(...)` accepts, each with the reflected hook it registers.
const HOOKS: [(&str, &str); 5] = [
    ("Start", "ReflectComponentStart"),
    ("Update", "ReflectComponentUpdate"),
    ("Reset", "ReflectComponentReset"),
    ("Hud", "ReflectComponentHud"),
    ("Gizmos", "ReflectComponentGizmos"),
];

/// The arguments of `#[component(...)]`.
#[derive(Default)]
struct ComponentArgs {
    uuid: Option<Uuid>,
    hooks: Vec<Ident>,
    can_disable: bool,
}

impl ComponentArgs {
    fn parser(&mut self) -> impl syn::parse::Parser<Output = ()> + '_ {
        syn::meta::parser(move |meta| {
            if meta.path.is_ident("uuid") {
                let lit: LitStr = meta.value()?.parse()?;
                let uuid = Uuid::parse_str(&lit.value())
                    .map_err(|err| syn::Error::new_spanned(&lit, format!("invalid uuid: {err}")))?;
                self.uuid = Some(uuid);
                Ok(())
            } else if meta.path.is_ident("hooks") {
                meta.parse_nested_meta(|hook| {
                    let Some(ident) = hook.path.get_ident() else {
                        return Err(hook.error("expected a hook name"));
                    };
                    if !HOOKS.iter().any(|(name, _)| ident == name) {
                        return Err(hook.error(
                            "unknown hook, expected one of Start, Update, Reset, Hud, Gizmos",
                        ));
                    }
                    self.hooks.push(ident.clone());
                    Ok(())
                })
            } else if meta.path.is_ident("can_disable") {
                self.can_disable = true;
                Ok(())
            } else {
                Err(meta.error("expected `uuid = \"...\"`, `hooks(...)` or `can_disable`"))
            }
        })
    }
}

pub fn component(args: TokenStream, input: TokenStream) -> TokenStream {
    let mut parsed = ComponentArgs::default();
    let parser = parsed.parser();
    parse_macro_input!(args with parser);
    let input = parse_macro_input!(input as DeriveInput);
    expand(parsed, input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand(args: ComponentArgs, mut input: DeriveInput) -> syn::Result<TokenStream2> {
    let Some(uuid) = args.uuid else {
        return Err(syn::Error::new(
            proc_macro2::Span::call_site(),
            "a component needs `uuid = \"...\"`, the id saved scenes know its type by",
        ));
    };
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new(
            input.generics.span(),
            "a component cannot be generic",
        ));
    }
    let name = input.ident.clone();

    let mut metas = vec![
        quote!(calyx_engine::reflect::ReflectDefault),
        quote!(calyx_engine::utils::ReflectTypeUuidDynamic),
        quote!(calyx_engine::component::ReflectComponent),
    ];
    for hook in &args.hooks {
        let (_, meta) = HOOKS
            .iter()
            .find(|(name, _)| hook == name)
            .expect("hooks are checked while parsing");
        let meta = Ident::new(meta, hook.span());
        metas.push(quote!(calyx_engine::component::#meta));
    }
    let reflect = match reflect_type::expand_with(&input, &metas) {
        Ok(reflect) => reflect,
        Err(err) => return Ok(err.write_errors()),
    };
    strip_reflect_attrs(&mut input);

    let type_uuid = type_uuid_impl(&name, &input.generics, uuid);
    let storage = storage_impl(&name);
    let can_disable = args.can_disable.then(|| {
        quote! {
            fn can_disable(&self) -> bool {
                true
            }
        }
    });

    Ok(quote! {
        #[derive(
            calyx_engine::__private::serde::Serialize,
            calyx_engine::__private::serde::Deserialize
        )]
        #[serde(crate = "calyx_engine::__private::serde")]
        #input

        #reflect
        #type_uuid
        #storage

        #[automatically_derived]
        impl calyx_engine::component::Component for #name {
            #can_disable
        }
    })
}

/// Removes the reflection helper attributes, which no derive declares here:
/// the attribute has read them already.
fn strip_reflect_attrs(input: &mut DeriveInput) {
    fn keep(attr: &Attribute) -> bool {
        !["reflect", "reflect_attr", "reflect_skip"]
            .iter()
            .any(|name| attr.path().is_ident(name))
    }
    input.attrs.retain(keep);
    match &mut input.data {
        Data::Struct(data) => {
            for field in data.fields.iter_mut() {
                field.attrs.retain(keep);
            }
        }
        Data::Enum(data) => {
            for variant in data.variants.iter_mut() {
                variant.attrs.retain(keep);
                for field in variant.fields.iter_mut() {
                    field.attrs.retain(keep);
                }
            }
        }
        Data::Union(_) => {}
    }
}

/// The hidden storage impl: how the scene binds, reads, removes and
/// serializes the component without its Rust type.
fn storage_impl(name: &Ident) -> TokenStream2 {
    quote! {
        #[automatically_derived]
        impl calyx_engine::__private::ComponentStorage for #name {
            fn component_type_id(&self) -> calyx_engine::__private::legion::storage::ComponentTypeId {
                calyx_engine::__private::legion::storage::ComponentTypeId::of::<#name>()
            }
            fn get_instance<'a>(
                &self,
                entry: &'a calyx_engine::__private::legion::world::EntryRef,
            ) -> ::core::option::Option<&'a dyn calyx_engine::component::Component> {
                let instance = entry.get_component::<#name>().ok()?;
                ::core::option::Option::Some(instance)
            }
            fn get_instance_mut<'a>(
                &self,
                entry: &'a mut calyx_engine::__private::legion::world::Entry,
            ) -> ::core::option::Option<&'a mut dyn calyx_engine::component::Component> {
                let instance = entry.get_component_mut::<#name>().ok()?;
                ::core::option::Option::Some(instance)
            }
            fn bind_instance(
                &self,
                entry: &mut calyx_engine::__private::legion::world::Entry,
                instance: ::std::boxed::Box<dyn calyx_engine::reflect::Reflect>,
            ) -> bool {
                if let ::core::result::Result::Ok(instance) = instance.downcast::<#name>() {
                    entry.add_component(*instance);
                    true
                } else {
                    false
                }
            }
            fn split_world<'w>(
                &self,
                world: &'w mut calyx_engine::__private::legion::World,
            ) -> (
                calyx_engine::__private::legion::world::SubWorld<'w>,
                calyx_engine::__private::legion::world::SubWorld<'w>,
            ) {
                world.split::<&mut #name>()
            }
            fn split_instance_mut<'a>(
                &self,
                entry: calyx_engine::__private::legion::world::EntryMut<'a>,
            ) -> ::core::option::Option<&'a mut dyn calyx_engine::component::Component> {
                let instance = entry.into_component_mut::<#name>().ok()?;
                ::core::option::Option::Some(instance)
            }
            fn remove_instance(&self, entry: &mut calyx_engine::__private::legion::world::Entry) {
                entry.remove_component::<#name>();
            }
            fn serialize(&self) -> ::core::option::Option<calyx_engine::__private::serde_json::Value> {
                calyx_engine::__private::serde_json::to_value(self).ok()
            }
            fn deserialize(
                &self,
                value: &calyx_engine::__private::serde_json::Value,
            ) -> ::core::result::Result<
                ::std::boxed::Box<dyn calyx_engine::reflect::Reflect>,
                calyx_engine::__private::serde_json::Error,
            > {
                let value: #name = calyx_engine::__private::serde::Deserialize::deserialize(value)?;
                ::core::result::Result::Ok(::std::boxed::Box::new(value))
            }
            fn deserialize_remapped(
                &self,
                value: &calyx_engine::__private::serde_json::Value,
                remap: &calyx_engine::scene::IdRemap,
            ) -> ::core::result::Result<
                ::std::boxed::Box<dyn calyx_engine::reflect::Reflect>,
                calyx_engine::__private::serde_json::Error,
            > {
                let value: #name = calyx_engine::scene::deserialize_remapped(value, remap)?;
                ::core::result::Result::Ok(::std::boxed::Box::new(value))
            }
        }
    }
}
