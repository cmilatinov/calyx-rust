use proc_macro2::TokenStream;
use quote::{format_ident, quote, ToTokens};
use syn::Path;

/// The `TypeName` and `Reflect` impls of `name`. `reflect_methods` adds
/// methods to the `Reflect` impl, overriding its defaults, such as
/// `as_enum` for an enum.
pub(crate) fn type_name_and_reflect_impls(
    name: &impl ToTokens,
    reflect_methods: TokenStream,
) -> TokenStream {
    quote! {
        #[automatically_derived]
        impl calyx_engine::reflect::TypeName for #name {
            #[inline]
            fn type_name() -> &'static str { std::any::type_name::<Self>() }
            #[inline]
            fn type_name_short() -> &'static str { stringify!(#name) }
        }

        #[automatically_derived]
        impl calyx_engine::reflect::Reflect for #name {
            #[inline]
            fn as_any(&self) -> &dyn ::core::any::Any { self }
            #[inline]
            fn as_any_mut(&mut self) -> &mut dyn ::core::any::Any { self }
            #[inline]
            fn as_reflect(&self) -> &dyn calyx_engine::reflect::Reflect { self }
            #[inline]
            fn as_reflect_mut(&mut self) -> &mut dyn calyx_engine::reflect::Reflect { self }
            #[inline]
            fn into_any(self: ::std::boxed::Box<Self>) -> ::std::boxed::Box<dyn ::core::any::Any> { self }
            #[inline]
            fn assign(&mut self, value: ::std::boxed::Box<dyn calyx_engine::reflect::Reflect>) -> bool {
                if let Ok(value) = value.downcast::<#name>() {
                    *self = *value;
                    true
                } else {
                    false
                }
            }
            #reflect_methods
        }
    }
}

pub(crate) fn reflected_type_impl(
    name: &impl ToTokens,
    body: TokenStream,
    inventory_submit: TokenStream,
) -> TokenStream {
    quote! {
        #[automatically_derived]
        impl calyx_engine::reflect::ReflectedType for #name {
            fn register(registry: &mut calyx_engine::reflect::type_registry::TypeRegistry) {
                #body
            }
        }

        #inventory_submit
    }
}

pub(crate) fn register_trait_meta_impls(
    name: &impl ToTokens,
    traits: impl IntoIterator<Item = Path>,
) -> syn::Result<TokenStream> {
    let mut tokens = TokenStream::new();
    for trait_path in traits {
        let Some(segment) = trait_path.segments.last() else {
            return Err(syn::Error::new_spanned(
                &trait_path,
                "expected a trait path, for example `Default`",
            ));
        };
        let reflect_trait_ident = format_ident!("Reflect{}", segment.ident);
        tokens = quote! {
            #tokens
            registry.meta_impls::<#name, #reflect_trait_ident>();
        };
    }
    Ok(tokens)
}
