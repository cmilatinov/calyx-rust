#[calyx_engine_derive::component(hooks(Fly))]
struct UnknownHook;

#[calyx_engine_derive::component(hooks(Update))]
struct MissingUuid;

#[calyx_engine_derive::component(uuid = "not-a-uuid")]
struct MalformedUuid;

#[calyx_engine_derive::component(uuid = "5d0f3a51-2b8e-4c0e-9a57-1f6a0f9e2c41")]
struct Generic<T>(T);

fn main() {}
