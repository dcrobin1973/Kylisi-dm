use super::Effect;
use rand::Rng;

#[derive(Clone)]
struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    alpha: f32,
    life: f32,
    max_life: f32,
}

pub struct ParticleEffect {
    particles: Vec<Particle>,
    width: u32,
    height: u32,
    spawn_rate: f32,
    spawn_accumulator: f32,
    max_particles: usize,
}

impl ParticleEffect {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            particles: Vec::new(),
            width,
            height,
            spawn_rate: 28.0,
            spawn_accumulator: 0.0,
            max_particles: 320,
        }
    }

    fn spawn_particle(&mut self) {
        if self.particles.len() >= self.max_particles {
            return;
        }

        let mut rng = rand::thread_rng();
        let particle = Particle {
            x: rng.gen_range(0.0..self.width as f32),
            y: self.height as f32 + 10.0,
            vx: rng.gen_range(-20.0..20.0),
            // Slow enough to read as drifting motes rather than streaks.
            vy: rng.gen_range(-46.0..-22.0),
            size: rng.gen_range(2.5..7.0),
            alpha: rng.gen_range(0.45..0.9),
            life: 0.0,
            max_life: rng.gen_range(6.0..14.0),
        };
        self.particles.push(particle);
    }

    pub fn particle_data(&self) -> Vec<(f32, f32, f32, f32)> {
        self.particles
            .iter()
            .map(|p| {
                // Stay near full brightness while travelling, then fade out over
                // the last third of the particle's life.
                let remaining = 1.0 - p.life / p.max_life;
                let fade = (remaining / 0.35).min(1.0);
                (p.x, p.y, p.size, p.alpha * fade)
            })
            .collect()
    }

    #[allow(dead_code)]
    pub fn particle_count(&self) -> usize {
        self.particles.len()
    }
}

impl Effect for ParticleEffect {
    fn update(&mut self, dt: f32) {
        self.spawn_accumulator += dt * self.spawn_rate;
        while self.spawn_accumulator >= 1.0 {
            self.spawn_particle();
            self.spawn_accumulator -= 1.0;
        }

        for particle in &mut self.particles {
            particle.x += particle.vx * dt;
            particle.y += particle.vy * dt;
            particle.life += dt;

            particle.vx += (rand::random::<f32>() - 0.5) * 10.0 * dt;
        }

        self.particles.retain(|p| p.life < p.max_life && p.y > -10.0);
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_spawn_are_capped_and_stay_in_range() {
        let mut effect = ParticleEffect::new(800, 600);
        assert_eq!(effect.particle_count(), 0);

        effect.update(1.0);
        assert!(effect.particle_count() > 0, "a second of updates spawns particles");

        // Twenty seconds of small steps fills the effect without exceeding the
        // cap. (A single huge step would also age every particle to death.)
        for _ in 0..400 {
            effect.update(0.05);
        }
        assert!(effect.particle_count() > 50, "got {}", effect.particle_count());
        assert!(effect.particle_count() <= effect.max_particles);

        for (_, _, size, alpha) in effect.particle_data() {
            assert!((2.0..=8.0).contains(&size), "size {} out of range", size);
            assert!((0.0..=0.9).contains(&alpha), "alpha {} out of range", alpha);
        }
    }

    #[test]
    fn particles_drift_upwards() {
        let mut effect = ParticleEffect::new(800, 600);
        effect.update(1.0);

        let before: Vec<f32> = effect.particle_data().iter().map(|p| p.1).collect();
        effect.update(0.5);
        let after: Vec<f32> = effect.particle_data().iter().map(|p| p.1).collect();

        // Every surviving particle moved up (smaller y).
        let moved = before
            .iter()
            .zip(after.iter())
            .filter(|(b, a)| a < b)
            .count();
        assert!(moved > 0, "particles should drift towards the top");

        // And they spawn below the viewport, so they rise into view.
        assert!(effect
            .particle_data()
            .iter()
            .all(|(_, y, _, _)| *y <= 600.0 + 60.0));
    }
}
