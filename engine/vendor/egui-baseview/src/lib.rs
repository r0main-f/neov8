mod renderer;
mod translate;
mod window;

pub use window::{
    design_width_id, idle_check_id, window_scale_id, DesignWidth, EguiWindow, IdleCheck, Queue,
    WindowScale,
};

pub use egui;
pub use renderer::GraphicsConfig;
