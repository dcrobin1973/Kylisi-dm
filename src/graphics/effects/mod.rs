mod particles;

pub use particles::ParticleEffect;

pub trait Effect {
    fn update(&mut self, dt: f32);
    fn resize(&mut self, width: u32, height: u32);
}
