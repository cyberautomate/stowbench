struct View {
    to_camera: mat4x4<f32>,
    to_screen: mat4x4<f32>,
    front: vec4<f32>,
    back: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;

struct Point {
    @builtin(position) screen: vec4<f32>,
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
    let color = select(view.back.rgb, view.front.rgb, is_front);
    return vec4(color * brightness, 1.0);
}
