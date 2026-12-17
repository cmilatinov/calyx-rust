use crate::fq::{FQBox, FQOption, FQReflect, FQResult};
use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, DeriveInput};

pub fn derive_component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = input.ident;
    let expanded = quote! {
        #[automatically_derived]
        impl calyx_engine::component::ComponentInstance for #name {
            fn component_type_id(&self) -> calyx_engine::legion::storage::ComponentTypeId {
                calyx_engine::legion::storage::ComponentTypeId::of::<#name>()
            }
            fn get_instance<'a>(
                &self, entry: &'a calyx_engine::legion::world::EntryRef
            ) -> #FQOption<&'a dyn calyx_engine::component::Component> {
                let instance = entry.get_component::<#name>().ok()?;
                #FQOption::Some(instance)
            }
            fn get_instance_mut<'a>(
                &self, entry: &'a mut calyx_engine::legion::world::Entry
            ) -> #FQOption<&'a mut dyn calyx_engine::component::Component> {
                let instance = entry.get_component_mut::<#name>().ok()?;
                #FQOption::Some(instance)
            }
            fn bind_instance(
                &self,
                entry: &mut calyx_engine::legion::world::Entry,
                instance: #FQBox<dyn #FQReflect>
            ) -> bool {
                if let Ok(instance) = instance.downcast::<#name>() {
                    entry.add_component(*instance);
                    true
                } else {
                    false
                }
            }
            fn split_world<'w>(
                &self, world: &'w mut calyx_engine::legion::World
            ) -> (calyx_engine::legion::world::SubWorld<'w>, calyx_engine::legion::world::SubWorld<'w>) {
                world.split::<&mut #name>()
            }
            fn split_instance_mut<'a>(
                &self, entry: calyx_engine::legion::world::EntryMut<'a>
            ) -> #FQOption<&'a mut dyn calyx_engine::component::Component> {
                let instance = entry.into_component_mut::<#name>().ok()?;
                #FQOption::Some(instance)
            }
            fn remove_instance(
                &self, entry: &mut calyx_engine::legion::world::Entry
            ) {
                entry.remove_component::<#name>();
            }
            fn serialize(&self) -> #FQOption<serde_json::Value> {
                serde_json::to_value(self).ok()
            }
            fn deserialize(
                &self, value: &serde_json::Value
            ) -> #FQResult<#FQBox<dyn #FQReflect>, serde_json::Error> {
                let value: #name = serde::Deserialize::deserialize(value)?;
                let value: #FQBox<dyn #FQReflect> = #FQBox::new(value);
                #FQResult::Ok(value)
            }
            fn deserialize_remapped(
                &self,
                value: &serde_json::Value,
                remap: &calyx_engine::scene::IdRemap,
            ) -> #FQResult<#FQBox<dyn #FQReflect>, serde_json::Error> {
                let value: #name = calyx_engine::scene::deserialize_remapped(value, remap)?;
                let value: #FQBox<dyn #FQReflect> = #FQBox::new(value);
                #FQResult::Ok(value)
            }
        }
    };
    TokenStream::from(expanded)
}
