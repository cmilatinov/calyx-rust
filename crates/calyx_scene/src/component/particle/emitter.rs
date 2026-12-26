//! The CPU side of one simulated particle system.
//!
//! The particles themselves live on the GPU. The CPU keeps what it needs to
//! decide what spawns, and where, without reading them back: the emission
//! state, the random generator the init modules draw from, and a life ledger
//! holding each slot's age and lifetime. The ledger advances ages with the
//! same `f32` arithmetic as the update kernel, so it knows which slots are
//! alive on the GPU, the live count, and the lowest free slot.

use super::data::{
    Particle, ParticleRng, SimulationSpace, DEFAULT_RNG_SEED, MIN_PARTICLE_LIFETIME,
};
use super::ComponentParticleSystem;
use crate::math::Transform;
use uuid::Uuid;

use super::emission::EmissionState;

/// One particle to write into a slot of the GPU particle buffer, laid out as
/// the `Spawn` struct of `particles_simulate.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ParticleSpawn {
    /// The particle as the init modules built it.
    pub particle: Particle,
    /// Slot the particle goes into.
    pub slot: u32,
    /// Index of the first of the frame's steps the particle lives through:
    /// the steps after the one it spawned in.
    pub first_step: u32,
    _padding: [u32; 2],
}

/// What the ledger knows about one slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LedgerSlot {
    /// Seconds since the slot's particle spawned.
    pub age: f32,
    /// Seconds the particle lives.
    pub lifetime: f32,
    /// How many particles the system spawned before this one, so live slots
    /// order by spawn.
    pub spawn_index: u64,
}

impl LedgerSlot {
    const FREE: Self = Self {
        age: Particle::DEAD.age,
        lifetime: Particle::DEAD.lifetime,
        spawn_index: 0,
    };

    /// Whether the slot's particle is alive, by the same test as the shader.
    pub fn is_alive(&self) -> bool {
        Particle {
            age: self.age,
            lifetime: self.lifetime,
            ..Default::default()
        }
        .is_alive()
    }
}

/// Emission, random generator and life ledger of one system, with the work
/// the current frame queued for the GPU.
pub struct EmitterState {
    emission: EmissionState,
    rng: ParticleRng,
    slots: Vec<LedgerSlot>,
    live: u32,
    /// No slot below this one is free.
    lowest_free: usize,
    spawned: u64,
    /// The positive step lengths queued this frame, in order.
    steps: Vec<f32>,
    /// The particles spawned this frame, at most one per slot.
    spawns: Vec<ParticleSpawn>,
    /// Index in `spawns` of each slot's spawn this frame.
    pending: Vec<Option<u32>>,
}

impl EmitterState {
    /// A fresh system with `capacity` free slots, its random generator seeded
    /// from its object's id.
    pub fn new(seed: Uuid, capacity: u32) -> Self {
        let mut state = Self {
            emission: EmissionState::default(),
            rng: ParticleRng::seeded(seed.as_u128() as u64 ^ DEFAULT_RNG_SEED),
            slots: Vec::new(),
            live: 0,
            lowest_free: 0,
            spawned: 0,
            steps: Vec::new(),
            spawns: Vec::new(),
            pending: Vec::new(),
        };
        state.set_capacity(capacity);
        state
    }

    /// Number of slots.
    pub fn capacity(&self) -> u32 {
        self.slots.len() as u32
    }

    /// Resizes the ledger to `capacity` slots. Particles in slots past the
    /// new capacity are gone.
    pub fn set_capacity(&mut self, capacity: u32) {
        let capacity = capacity as usize;
        if capacity < self.slots.len() {
            let dropped = self.slots[capacity..]
                .iter()
                .filter(|slot| slot.is_alive())
                .count() as u32;
            self.live -= dropped;
        }
        self.slots.resize(capacity, LedgerSlot::FREE);
        self.pending.resize(capacity, None);
        self.lowest_free = self.lowest_free.min(capacity);
    }

    /// Number of live particles.
    pub fn live_count(&self) -> u32 {
        self.live
    }

    /// How many slots from the first one on hold every live particle. Spawns take the lowest
    /// free slot, so this follows the live count rather than the capacity.
    pub fn used_slots(&self) -> u32 {
        let last = self.slots.iter().rposition(LedgerSlot::is_alive);
        last.map_or(0, |last| last as u32 + 1)
    }

    /// The ledger, one entry per slot.
    #[cfg(any(test, feature = "test-support"))]
    pub fn slots(&self) -> &[LedgerSlot] {
        &self.slots
    }

    /// The step lengths queued since [`Self::finish_frame`].
    pub fn steps(&self) -> &[f32] {
        &self.steps
    }

    /// The particles spawned since [`Self::finish_frame`].
    pub fn spawns(&self) -> &[ParticleSpawn] {
        &self.spawns
    }

    /// Forgets the frame's queued steps and spawns once the GPU work for
    /// them is recorded.
    pub fn finish_frame(&mut self) {
        self.steps.clear();
        for spawn in self.spawns.drain(..) {
            self.pending[spawn.slot as usize] = None;
        }
    }

    /// Advances the system by `delta_time`: ages the live slots, then spawns
    /// what emission asks for into the lowest free slots, under the
    /// `max_particles` cap. A zero `delta_time` only emits a pending burst.
    pub fn step(
        &mut self,
        system: &ComponentParticleSystem,
        delta_time: f32,
        emitter_transform: &Transform,
    ) {
        if delta_time > 0.0 {
            self.advance(delta_time);
        }
        if !system.active {
            return;
        }
        let requested = system
            .emission
            .emit(&mut self.emission, delta_time, &mut self.rng);
        let loop_time = system.emission.loop_time(&self.emission);
        let cap = system.emission.max_particles.min(self.capacity());
        let count = requested.min(cap.saturating_sub(self.live));
        let space = SimulationSpace {
            emitter: emitter_transform,
            local: system.local_space,
        };
        for _ in 0..count {
            let mut particle = Particle::default();
            system.shape.init(&mut particle, &mut self.rng, space);
            system.velocity.init(&mut particle, &mut self.rng, space);
            system.forces.init(&mut particle, space);
            particle.lifetime = system
                .lifetime
                .sample(loop_time, || self.rng.scalar())
                .max(MIN_PARTICLE_LIFETIME);
            system.size.init(&mut particle, &mut self.rng);
            self.spawn(particle);
        }
    }

    /// The ledger half of the update kernel: `advance_age` for every live
    /// slot, freeing the ones that die.
    fn advance(&mut self, delta_time: f32) {
        self.steps.push(delta_time);
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if !slot.is_alive() {
                continue;
            }
            slot.age += delta_time;
            if !slot.is_alive() {
                self.live -= 1;
                self.lowest_free = self.lowest_free.min(index);
            }
        }
    }

    fn spawn(&mut self, particle: Particle) {
        let slot = (self.lowest_free..self.slots.len())
            .find(|&index| !self.slots[index].is_alive())
            .expect("a system under its cap has a free slot");
        self.lowest_free = slot + 1;
        self.live += 1;
        self.slots[slot] = LedgerSlot {
            age: particle.age,
            lifetime: particle.lifetime,
            spawn_index: self.spawned,
        };
        self.spawned += 1;
        let spawn = ParticleSpawn {
            particle,
            slot: slot as u32,
            first_step: self.steps.len() as u32,
            _padding: [0; 2],
        };
        // A slot freed and filled again within the frame keeps only its
        // latest particle.
        match self.pending[slot] {
            Some(index) => self.spawns[index as usize] = spawn,
            None => {
                self.pending[slot] = Some(self.spawns.len() as u32);
                self.spawns.push(spawn);
            }
        }
    }
}

#[cfg(test)]
mod tests;
