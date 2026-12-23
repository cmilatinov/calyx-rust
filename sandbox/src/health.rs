//! Health: how much damage an object can take, whether it is dead, and the
//! lost-health trail its health bar draws.

mod health_trail;
use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
pub use health_trail::HealthDamageTrail;

#[component(uuid = "8f0175f4-1a76-4c43-8932-6462f9005ab4", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Health")]
#[serde(default)]
pub struct ComponentHealth {
    pub max_health: f32,
    pub current_health: f32,
    pub destroy_on_death: bool,
    pub dead: bool,
    #[serde(skip)]
    #[reflect_skip]
    pub damage_trail: HealthDamageTrail,
}

impl Default for ComponentHealth {
    fn default() -> Self {
        Self {
            max_health: 100.0,
            current_health: 100.0,
            destroy_on_death: false,
            dead: false,
            damage_trail: Default::default(),
        }
    }
}

impl ComponentUpdate for ComponentHealth {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let _ = this.write(scene, |health| {
            health.damage_trail.advance(
                resources.time.delta_time(),
                health.current_health,
                health.max_health,
                health.dead,
            )
        });
    }
}

impl ComponentHealth {
    pub(crate) fn apply_damage(&mut self, amount: f32) -> bool {
        if self.dead || !amount.is_finite() || amount <= 0.0 {
            return self.dead;
        }

        self.damage_trail
            .observe(self.current_health, self.max_health, self.dead);
        self.current_health = (self.current_health - amount).max(0.0);
        self.dead = self.current_health <= f32::EPSILON;
        self.damage_trail
            .observe(self.current_health, self.max_health, self.dead);
        self.dead
    }

    pub(crate) fn restore_full(&mut self) {
        self.max_health = self.max_health.max(0.0);
        self.current_health = self.max_health;
        self.dead = false;
        self.damage_trail
            .reset(self.current_health, self.max_health, self.dead);
    }
}

#[cfg(test)]
mod tests;
