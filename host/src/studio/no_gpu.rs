// Stands in for gpu.rs where there are no windows: only tests run there.
use crate::play::Frame;
use rattle_engine::engine::Engine;
use rattle_engine::render::Scene;

pub struct Gpu {
    pub name: String,
    pub soft: bool,
    pub shadowed: usize,
    pub waited: std::time::Duration,
}

pub fn cards() -> Vec<(String, u64)> {
    Vec::new()
}

impl Gpu {
    pub fn new() -> Result<Gpu, String> {
        Err("not on this system".into())
    }

    pub fn answer(&self) {}

    pub fn draw(&mut self, _: &Engine, _: &Scene, _: usize, _: usize) -> Result<Frame, String> {
        Err("not on this system".into())
    }
}
