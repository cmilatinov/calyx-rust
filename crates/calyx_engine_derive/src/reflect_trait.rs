use proc_macro::TokenStream;

use proc_macro2::{Ident, Span};
use quote::quote;
use syn::parse::Parse;
use syn::{parse_macro_input, Attribute, ItemTrait, Token};

#[derive(Debug)]
pub(crate) struct TraitInfo {
    item_trait: ItemTrait,
}

impl Parse for TraitInfo {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let lookahead = input.lookahead1();
        if lookahead.peek(Token![pub]) || lookahead.peek(Token![trait]) {
            let mut item_trait: ItemTrait = input.parse()?;
            item_trait.attrs = attrs;
            Ok(TraitInfo { item_trait })
        } else {
            Err(lookahead.error())
        }
    }
}

pub(crate) fn reflect_trait(_args: TokenStream, input: TokenStream) -> TokenStream {
    let trait_info = parse_macro_input!(input as TraitInfo);
    let item_trait = &trait_info.item_trait;
    let trait_ident = &item_trait.ident;
    let trait_vis = &item_trait.vis;
    let reflect_trait_ident =
        Ident::new(&format!("Reflect{}", item_trait.ident), Span::call_site());
    TokenStream::from(quote! {
        #item_trait

        #[derive(::core::clone::Clone, calyx_engine::utils::TypeUuid)]
        #trait_vis struct #reflect_trait_ident {
            get_func: fn(&dyn calyx_engine::reflect::Reflect) -> ::core::option::Option<&dyn #trait_ident>,
            get_mut_func: fn(&mut dyn calyx_engine::reflect::Reflect) -> ::core::option::Option<&mut dyn #trait_ident>,
            get_boxed_func: fn(::std::boxed::Box<dyn calyx_engine::reflect::Reflect>) -> ::core::result::Result<::std::boxed::Box<dyn #trait_ident>, ::std::boxed::Box<dyn calyx_engine::reflect::Reflect>>,
        }

        #[automatically_derived]
        impl calyx_engine::reflect::TraitMeta for #reflect_trait_ident {}

        #[automatically_derived]
        impl #reflect_trait_ident {
            pub fn get<'a>(&self, value: &'a dyn calyx_engine::reflect::Reflect) -> ::core::option::Option<&'a dyn #trait_ident> {
                (self.get_func)(value)
            }
            pub fn get_mut<'a>(&self, value: &'a mut dyn calyx_engine::reflect::Reflect) -> ::core::option::Option<&'a mut dyn #trait_ident> {
                (self.get_mut_func)(value)
            }
            pub fn get_boxed(&self, value: ::std::boxed::Box<dyn calyx_engine::reflect::Reflect>) -> ::core::result::Result<::std::boxed::Box<dyn #trait_ident>, ::std::boxed::Box<dyn calyx_engine::reflect::Reflect>> {
                (self.get_boxed_func)(value)
            }
        }

        #[automatically_derived]
        impl<T: #trait_ident + calyx_engine::reflect::Reflect + calyx_engine::utils::TypeUuid> calyx_engine::reflect::TraitMetaFrom<T> for #reflect_trait_ident {
            fn trait_meta() -> Self {
                Self {
                    get_func: |reflect_value| {
                        <dyn calyx_engine::reflect::Reflect>::downcast_ref::<T>(reflect_value).map(|value| value as &dyn #trait_ident)
                    },
                    get_mut_func: |reflect_value| {
                        <dyn calyx_engine::reflect::Reflect>::downcast_mut::<T>(reflect_value).map(|value| value as &mut dyn #trait_ident)
                    },
                    get_boxed_func: |reflect_value| {
                        <dyn calyx_engine::reflect::Reflect>::downcast::<T>(reflect_value).map(|value| value as ::std::boxed::Box<dyn #trait_ident>)
                    }
                }
            }
        }
    })
}
