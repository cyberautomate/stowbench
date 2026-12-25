struct View {
    to_camera: mat4x4<f32>,
    to_screen: mat4x4<f32>,
    // 1 if the part is a mirror image, which turns every triangle inside out
    is_mirrored: u32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var<uniform> outside: vec4<f32>;

const INSIDE = vec3(0.85, 0.38, 0.30);

struct Point {
    // The same point must get the same depth when a mark is drawn over it.
    @builtin(position) @invariant screen: vec4<f32>,
    @location(0) camera: vec3<f32>,
}

@vertex
fn vertex(@location(0) position: vec3<f32>) -> Point {
    let camera = view.to_camera * vec4(position, 1.0);
    return Point(view.to_screen * camera, camera.xyz);
}

// Each triangle is lit as a flat surface, because that is what gets printed.
// Its direction is worked out here, so it does not need to be stored.
@fragment
fn fragment(point: Point, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    var normal = normalize(cross(dpdx(point.camera), dpdy(point.camera)));
    // Light the side that can be seen, whichever way the triangle faces.
    if dot(normal, point.camera) > 0.0 {
        normal = -normal;
    }
    let main_light = max(dot(normal, normalize(vec3(-0.4, 0.7, 0.8))), 0.0);
    let side_light = max(dot(normal, normalize(vec3(0.9, 0.1, 0.4))), 0.0);
    let brightness = 0.28 + 0.62 * main_light + 0.18 * side_light;
    // The inside of a model shows only through a hole or a flipped face.
    let is_outside = is_front != (view.is_mirrored == 1u);
    var color = select(INSIDE, outside.rgb, is_outside);
    // Light does not show on black, so very dark colors are made a little
    // lighter. Otherwise a black model would be a hole in the picture.
    let darkness = 1.0 - max(color.r, max(color.g, color.b));
    color += 0.2 * pow(darkness, 4.0);
    return vec4(color * brightness, 1.0);
}

// The same color as the lines of a mark.
const MARK = vec3(1.0, 0.0, 0.78);

@fragment
fn mark() -> @location(0) vec4<f32> {
    return vec4(MARK, 0.75);
}

// Fainter, because something is in front of it.
@fragment
fn mark_behind() -> @location(0) vec4<f32> {
    return vec4(MARK, 0.3);
}
