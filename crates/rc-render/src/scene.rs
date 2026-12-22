//! Camera, frustum, scene description and renderer configuration types.

use glam::{Mat4, Vec3, Vec4};
use rc_core::{BlockPos, Direction};

/// First-person camera in Minecraft angle conventions.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// Eye position in world blocks.
    pub position: Vec3,
    /// Minecraft yaw in degrees: 0 looks south (+Z), 90 looks west (-X).
    pub yaw: f32,
    /// Minecraft pitch in degrees: positive looks down.
    pub pitch: f32,
    /// Vertical field of view in degrees (vanilla default is 70).
    pub fov_y: f32,
    /// Viewport aspect ratio (width / height).
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            fov_y: 70.0,
            aspect: 16.0 / 9.0,
            near: 0.05,
            far: 320.0,
        }
    }
}

impl Camera {
    pub fn new(position: Vec3, yaw: f32, pitch: f32, aspect: f32) -> Self {
        Self {
            position,
            yaw,
            pitch,
            aspect: aspect.max(0.01),
            ..Default::default()
        }
    }

    /// Unit view direction. Yaw rotates around +Y; positive pitch looks down.
    pub fn forward(&self) -> Vec3 {
        let yaw = self.yaw.to_radians();
        let pitch = self.pitch.to_radians();
        let cp = pitch.cos();
        Vec3::new(-yaw.sin() * cp, -pitch.sin(), yaw.cos() * cp).normalize_or_zero()
    }

    /// Unit right vector.
    pub fn right(&self) -> Vec3 {
        let f = self.forward();
        // Facing +Z, right is -X in Minecraft's coordinate handedness.
        f.cross(Vec3::Y).normalize_or_zero()
    }

    pub fn up(&self) -> Vec3 {
        self.right().cross(self.forward()).normalize_or_zero()
    }

    pub fn view_matrix(&self) -> Mat4 {
        let f = self.forward();
        let up = if f.y.abs() > 0.999 {
            // Avoid a degenerate up vector when looking straight up or down.
            Vec3::new(
                -self.yaw.to_radians().sin(),
                0.0,
                self.yaw.to_radians().cos(),
            )
        } else {
            Vec3::Y
        };
        Mat4::look_at_rh(self.position, self.position + f, up)
    }

    pub fn projection_matrix(&self) -> Mat4 {
        self.projection_matrix_with_far(self.far)
    }

    pub fn projection_matrix_with_far(&self, far: f32) -> Mat4 {
        Mat4::perspective_rh(
            self.fov_y.clamp(10.0, 150.0).to_radians(),
            self.aspect.max(0.01),
            self.near.max(0.001),
            far.max(self.near + 1.0),
        )
    }

    pub fn view_projection(&self) -> Mat4 {
        self.view_projection_with_far(self.far)
    }

    pub fn view_projection_with_far(&self, far: f32) -> Mat4 {
        self.projection_matrix_with_far(far) * self.view_matrix()
    }
}

/// View frustum extracted from a view-projection matrix for wgpu clip space
/// (Y up in NDC, depth 0..=1).
#[derive(Clone, Copy, Debug)]
pub struct Frustum {
    /// Planes `[a, b, c, d]`, inside when `a*x + b*y + c*z + d >= 0`.
    pub planes: [Vec4; 6],
}

impl Frustum {
    pub fn from_view_projection(view_projection: &Mat4) -> Self {
        let c = view_projection.to_cols_array_2d();
        let row = |r: usize| Vec4::new(c[0][r], c[1][r], c[2][r], c[3][r]);
        let r0 = row(0);
        let r1 = row(1);
        let r2 = row(2);
        let r3 = row(3);
        let mut planes = [
            r3 + r0, // left:   w + x >= 0
            r3 - r0, // right:  w - x >= 0
            r3 + r1, // bottom: w + y >= 0
            r3 - r1, // top:    w - y >= 0
            r2,      // near:   z >= 0
            r3 - r2, // far:    w - z >= 0
        ];
        for p in &mut planes {
            let len = Vec3::new(p.x, p.y, p.z).length();
            if len > 1e-12 {
                *p /= len;
            }
        }
        Self { planes }
    }

    /// Conservative AABB visibility test using the positive vertex.
    pub fn intersects_aabb(&self, min: Vec3, max: Vec3) -> bool {
        for p in &self.planes {
            let px = if p.x >= 0.0 { max.x } else { min.x };
            let py = if p.y >= 0.0 { max.y } else { min.y };
            let pz = if p.z >= 0.0 { max.z } else { min.z };
            if p.x * px + p.y * py + p.z * pz + p.w < 0.0 {
                return false;
            }
        }
        true
    }

    pub fn intersects_point(&self, point: Vec3) -> bool {
        self.planes
            .iter()
            .all(|p| p.x * point.x + p.y * point.y + p.z * point.z + p.w >= 0.0)
    }
}

/// Simple coloured box used to render entities, hitboxes and debug volumes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityBox {
    pub min: Vec3,
    pub max: Vec3,
    /// Linear RGBA line colour.
    pub color: [f32; 4],
}

impl EntityBox {
    /// Box from a feet-centre position with full width and height.
    pub fn from_entity(position: Vec3, width: f32, height: f32, color: [f32; 4]) -> Self {
        let half = width * 0.5;
        Self {
            min: Vec3::new(position.x - half, position.y, position.z - half),
            max: Vec3::new(position.x + half, position.y + height, position.z + half),
            color,
        }
    }

    pub fn from_bounds(min: Vec3, max: Vec3, color: [f32; 4]) -> Self {
        Self { min, max, color }
    }
}

/// Renderer settings that can be changed at runtime.
#[derive(Clone, Debug)]
pub struct RenderConfig {
    /// View distance in chunks (1..=32).
    pub render_distance: u8,
    pub vsync: bool,
    /// Linear RGB background used when the sky pass is disabled.
    pub clear_color: [f32; 3],
    /// Fog begins at this fraction of the render distance.
    pub fog_start_factor: f32,
    /// Fog is fully opaque at this fraction of the render distance.
    pub fog_end_factor: f32,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            render_distance: 8,
            vsync: true,
            clear_color: [0.45, 0.62, 0.95],
            fog_start_factor: 0.60,
            fog_end_factor: 0.95,
        }
    }
}

/// Counters from the last rendered frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RendererStats {
    pub draw_calls: u32,
    pub triangles: u64,
    pub chunks_drawn: u32,
    pub chunks_total: u32,
}

/// Per-frame description of everything the renderer should draw.
#[derive(Clone, Copy, Debug)]
pub struct FrameScene<'a> {
    pub camera: Camera,
    /// World time in ticks (0..24000 is one day; 0 = sunrise).
    pub time_ticks: u64,
    /// View distance in chunks for this frame.
    pub render_distance: u8,
    /// Block to outline with a thin black box.
    pub outline: Option<(BlockPos, Direction)>,
    /// Coloured line boxes for entities.
    pub entities: &'a [EntityBox],
    /// Linear RGB fog colour.
    pub fog_color: [f32; 3],
    /// Draw the procedural sky gradient/sun pass.
    pub render_sky: bool,
}

impl<'a> FrameScene<'a> {
    pub fn new(camera: Camera) -> Self {
        Self {
            camera,
            time_ticks: 6000,
            render_distance: 8,
            outline: None,
            entities: &[],
            fog_color: [0.56, 0.72, 0.96],
            render_sky: true,
        }
    }

    pub fn with_entities(mut self, entities: &'a [EntityBox]) -> Self {
        self.entities = entities;
        self
    }

    pub fn with_outline(mut self, pos: BlockPos, face: Direction) -> Self {
        self.outline = Some((pos, face));
        self
    }
}

impl Default for FrameScene<'static> {
    fn default() -> Self {
        Self::new(Camera::default())
    }
}

pub const TICKS_PER_DAY: u64 = 24_000;

/// Sun direction for a world time. Time 0 is sunrise, 6000 noon, 18000 midnight.
pub fn sun_direction(time_ticks: u64) -> Vec3 {
    let angle = (time_ticks % TICKS_PER_DAY) as f32 / TICKS_PER_DAY as f32 * std::f32::consts::TAU;
    Vec3::new(angle.cos(), angle.sin(), 0.28).normalize_or_zero()
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 0 at night, 1 in full daylight, with smooth dawn/dusk transitions.
pub fn daylight_factor(time_ticks: u64) -> f32 {
    smoothstep(-0.12, 0.22, sun_direction(time_ticks).y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_directions_follow_minecraft_yaw_pitch() {
        let south = Camera::new(Vec3::ZERO, 0.0, 0.0, 1.0);
        assert!((south.forward() - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-5);
        let west = Camera::new(Vec3::ZERO, 90.0, 0.0, 1.0);
        assert!((west.forward() - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
        let down = Camera::new(Vec3::ZERO, 0.0, 90.0, 1.0);
        assert!((down.forward() - Vec3::new(0.0, -1.0, 0.0)).length() < 1e-5);
        let up = Camera::new(Vec3::ZERO, 0.0, -90.0, 1.0);
        assert!((up.forward() - Vec3::new(0.0, 1.0, 0.0)).length() < 1e-5);
        // Orthonormal basis.
        let cam = Camera::new(Vec3::ZERO, 37.0, 12.0, 1.0);
        assert!(cam.forward().dot(cam.right()).abs() < 1e-5);
        assert!(cam.forward().dot(cam.up()).abs() < 1e-5);
        assert!((cam.right().length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn frustum_keeps_boxes_in_front_and_culls_boxes_behind() {
        let cam = Camera::new(Vec3::ZERO, 0.0, 0.0, 16.0 / 9.0);
        let vp = cam.view_projection();
        let f = Frustum::from_view_projection(&vp);
        let front = glam::Vec3::new(0.0, 0.0, 10.0);
        assert!(f.intersects_aabb(front - Vec3::ONE, front + Vec3::ONE));
        assert!(f.intersects_point(glam::Vec3::new(0.0, 0.0, 20.0)));
        let behind = glam::Vec3::new(0.0, 0.0, -20.0);
        assert!(!f.intersects_aabb(behind - Vec3::ONE, behind + Vec3::ONE));
        assert!(!f.intersects_point(behind));
        // Far outside the field of view horizontally.
        let side = glam::Vec3::new(500.0, 0.0, 5.0);
        assert!(!f.intersects_aabb(side - Vec3::ONE, side + Vec3::ONE));
    }

    #[test]
    fn sun_and_daylight_progress_through_the_day() {
        assert!((sun_direction(0).y).abs() < 1e-5);
        assert!(sun_direction(6000).y > 0.9);
        assert!(sun_direction(18000).y < -0.9);
        assert_eq!(daylight_factor(6000), 1.0);
        assert_eq!(daylight_factor(18000), 0.0);
        let dawn = daylight_factor(0);
        assert!(dawn > 0.0 && dawn < 1.0);
    }

    #[test]
    fn entity_box_from_feet_center() {
        let b = EntityBox::from_entity(Vec3::new(10.0, 64.0, 10.0), 0.6, 1.8, [1.0; 4]);
        assert!((b.min.x - 9.7).abs() < 1e-6);
        assert!((b.max.x - 10.3).abs() < 1e-6);
        assert_eq!(b.min.y, 64.0);
        assert!((b.max.y - 65.8).abs() < 1e-5);
    }

    #[test]
    fn default_scene_is_ready_to_render() {
        let s = FrameScene::default();
        assert!(s.render_sky);
        assert_eq!(s.time_ticks, 6000);
        assert!(s.entities.is_empty());
        assert_eq!(RenderConfig::default().render_distance, 8);
    }
}
