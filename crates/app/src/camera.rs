use glam::{Mat4, Vec2, Vec3};

const FIELD_OF_VIEW: f32 = 35.0_f32.to_radians();
/// Stops just short of straight up and down, where "up" has no meaning.
const MAX_PITCH: f32 = 89.0_f32.to_radians();

/// Where the model is seen from.
///
/// The camera circles a target point. The model sits with its center at zero
/// and its Z axis pointing up, as it would on a printer.
#[derive(Clone, Debug)]
pub struct Camera {
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
    /// Half the length of the model's longest diagonal.
    radius: f32,
}

impl Camera {
    /// Looks at a whole model of the given radius from the front right.
    pub fn fitting(radius: f32) -> Self {
        // A model can be flat or a single point, but the view needs some size.
        let radius = radius.max(1e-3);
        Self {
            yaw: -60.0_f32.to_radians(),
            pitch: 25.0_f32.to_radians(),
            distance: radius / (FIELD_OF_VIEW / 2.0).sin() * 1.1,
            target: Vec3::ZERO,
            radius,
        }
    }

    /// Shows the whole model again, from the starting direction.
    pub fn reset(&mut self) {
        *self = Self::fitting(self.radius);
    }

    /// Keeps the same view of a model whose radius has changed.
    pub fn rescale(&mut self, radius: f32) {
        let radius = radius.max(1e-3);
        let factor = radius / self.radius;
        self.distance *= factor;
        self.target *= factor;
        self.radius = radius;
    }

    /// Moves to one spot. `facing` is the side to see it from, or zero to keep
    /// the current one.
    pub fn focus(&mut self, spot: Vec3, radius: f32, facing: Vec3) {
        self.target = spot.clamp_length_max(self.radius * 3.0);
        // Keep enough of the model in view to see where the spot is.
        let shown = (radius * 2.0).clamp(self.radius * 0.45, self.radius);
        self.distance = shown / (FIELD_OF_VIEW / 2.0).sin() * 1.1;
        if let Some(facing) = facing.try_normalize() {
            // A little from the side and from above, because a surface that is
            // seen straight on looks flat.
            let pitch = facing.z.clamp(-1.0, 1.0).asin() + 0.3;
            self.pitch = pitch.clamp(-MAX_PITCH, 65.0_f32.to_radians());
            // Straight up or down, any turn will do.
            if facing.truncate().length() > 0.01 {
                self.yaw = facing.y.atan2(facing.x) + 0.4;
            }
        }
    }

    /// Turns the model. One unit is one radian.
    pub fn turn(&mut self, by: Vec2) {
        self.yaw = (self.yaw - by.x) % std::f32::consts::TAU;
        self.pitch = (self.pitch + by.y).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Slides the model across the view. One unit is the height of the view.
    pub fn pan(&mut self, by: Vec2) {
        let height = 2.0 * self.distance * (FIELD_OF_VIEW / 2.0).tan();
        let right = Vec3::new(-self.yaw.sin(), self.yaw.cos(), 0.0);
        let up = right.cross(-self.direction());
        self.target += (up * by.y - right * by.x) * height;
        // Without a limit, a model can be lost far off to one side.
        self.target = self.target.clamp_length_max(self.radius * 3.0);
    }

    /// Keeps the same view of a model whose middle has moved by `shift`, so
    /// that what didn't move stays still on the screen.
    pub fn follow_middle(&mut self, shift: Vec3, radius: f32) {
        self.radius = radius.max(1e-3);
        self.target = (self.target - shift).clamp_length_max(self.radius * 3.0);
    }

    /// Moves closer when `factor` is above one, and away when it is below.
    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance / factor).clamp(self.radius * 0.05, self.radius * 50.0);
    }

    /// Turns positions around the model into positions in front of the camera.
    pub fn view(&self) -> Mat4 {
        let eye = self.target + self.direction() * self.distance;
        Mat4::look_at_rh(eye, self.target, Vec3::Z)
    }

    /// Turns positions in front of the camera into positions on the screen.
    pub fn projection(&self, aspect: f32) -> Mat4 {
        // Keep the whole model between the near and far limits.
        let reach = self.radius * 1.01 + self.target.length();
        let far = self.distance + reach;
        let near = (self.distance - reach).max(far * 1e-4);
        Mat4::perspective_rh(Self::angle(aspect), aspect, near, far)
    }

    /// The line that goes from the camera through a spot on the screen, as a
    /// start and a direction. The spot is given from -1 to 1, to the right and
    /// up.
    pub fn line_through(&self, spot: Vec2, aspect: f32) -> (Vec3, Vec3) {
        let forward = -self.direction();
        let right = Vec3::new(-self.yaw.sin(), self.yaw.cos(), 0.0);
        let up = right.cross(forward);
        let height = (Self::angle(aspect) / 2.0).tan();
        let direction = forward + (right * spot.x * aspect + up * spot.y) * height;
        (self.target - forward * self.distance, direction)
    }

    /// The angle between the top and the bottom of the view.
    fn angle(aspect: f32) -> f32 {
        // In a tall narrow view the width is what must fit the model.
        if aspect < 1.0 {
            2.0 * ((FIELD_OF_VIEW / 2.0).tan() / aspect).atan()
        } else {
            FIELD_OF_VIEW
        }
    }

    /// From the target toward the camera.
    fn direction(&self) -> Vec3 {
        let (yaw_sin, yaw_cos) = self.yaw.sin_cos();
        let (pitch_sin, pitch_cos) = self.pitch.sin_cos();
        Vec3::new(pitch_cos * yaw_cos, pitch_cos * yaw_sin, pitch_sin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a point near the model lands: x and y from -1 to 1, depth 0 to 1.
    fn on_screen(camera: &Camera, aspect: f32, point: Vec3) -> Vec3 {
        (camera.projection(aspect) * camera.view()).project_point3(point)
    }

    #[test]
    fn a_fitted_model_is_fully_visible_in_any_window_shape() {
        for radius in [0.0, 0.5, 50.0, 1e5] {
            let mut camera = Camera::fitting(radius);
            for aspect in [0.3, 1.0, 2.5] {
                for step in 0..60 {
                    camera.turn(Vec2::new(0.4, if step < 30 { 0.1 } else { -0.2 }));
                    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                        for point in [axis * radius, -axis * radius] {
                            let seen = on_screen(&camera, aspect, point);
                            assert!(seen.x.abs() <= 1.0 && seen.y.abs() <= 1.0, "{seen}");
                            assert!((0.0..=1.0).contains(&seen.z), "{seen}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_model_follows_the_mouse() {
        let start = Camera::fitting(10.0);
        let center = |camera: &Camera| on_screen(camera, 1.0, Vec3::ZERO);

        // A quarter of the view to the right, then up. The view is 2 units wide.
        let mut camera = start.clone();
        camera.pan(Vec2::new(0.25, 0.0));
        assert!((center(&camera).x - 0.5).abs() < 1e-3);
        let mut camera = start.clone();
        camera.pan(Vec2::new(0.0, -0.25));
        assert!((center(&camera).y - 0.5).abs() < 1e-3);

        // The side facing the camera moves the way it is dragged.
        let near_side = start.direction() * 10.0;
        let mut camera = start.clone();
        camera.turn(Vec2::new(0.2, 0.0));
        assert!(on_screen(&camera, 1.0, near_side).x > 0.01);
        let mut camera = start.clone();
        camera.turn(Vec2::new(0.0, 0.2));
        assert!(on_screen(&camera, 1.0, near_side).y < -0.01);
    }

    #[test]
    fn a_line_through_a_spot_is_seen_as_that_spot() {
        let mut camera = Camera::fitting(10.0);
        camera.turn(Vec2::new(0.5, 0.2));
        camera.pan(Vec2::new(0.1, -0.2));
        for aspect in [0.4, 1.7] {
            for spot in [Vec2::ZERO, Vec2::new(0.9, -0.3), Vec2::new(-0.5, 0.8)] {
                let (start, direction) = camera.line_through(spot, aspect);
                for distance in [camera.distance, camera.distance * 1.2] {
                    let seen = on_screen(&camera, aspect, start + direction * distance);
                    assert!((seen.truncate() - spot).length() < 1e-3, "{spot} {seen}");
                }
            }
        }
    }

    #[test]
    fn a_resized_model_looks_the_same() {
        let mut camera = Camera::fitting(10.0);
        camera.turn(Vec2::new(0.5, 0.2));
        camera.pan(Vec2::new(0.1, 0.1));
        camera.zoom(3.0);
        let point = Vec3::new(1.0, 2.0, 3.0);
        let before = on_screen(&camera, 1.5, point);
        camera.rescale(50.0);
        let after = on_screen(&camera, 1.5, point * 5.0);
        assert!((after - before).length() < 1e-3, "{before} {after}");
    }

    #[test]
    fn focus_shows_a_spot_from_the_side_it_faces() {
        for facing in [Vec3::X, -Vec3::Y, Vec3::Z, -Vec3::Z, Vec3::ONE] {
            let mut camera = Camera::fitting(10.0);
            let spot = Vec3::new(3.0, 4.0, 5.0);
            camera.focus(spot, 0.1, facing);
            let middle = on_screen(&camera, 1.5, spot);
            assert!(middle.truncate().length() < 1e-3, "{middle}");
            // What sticks out of the surface is nearer to the camera.
            let above = on_screen(&camera, 1.5, spot + facing * 0.1);
            assert!(above.z < middle.z, "{facing}");
        }
    }

    #[test]
    fn reset_undoes_everything() {
        let mut camera = Camera::fitting(10.0);
        let start = camera.view();
        camera.turn(Vec2::new(1.0, 5.0));
        camera.pan(Vec2::new(100.0, 3.0));
        camera.zoom(1e9);
        camera.zoom(1e-9);
        assert!(camera.view().is_finite() && camera.projection(1.5).is_finite());
        camera.reset();
        assert_eq!(camera.view(), start);
    }
}
