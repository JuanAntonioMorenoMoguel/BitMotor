//! Port of tests/Math/*.cpp: same cases and the same known values as the C++ version.
use bitmotor_core::colors;
use bitmotor_core::math::*;

fn near(a: f32, b: f32, epsilon: f32) {
    assert!((a - b).abs() <= epsilon, "{a} != {b} (±{epsilon})");
}
fn near2(a: Vec2, b: Vec2) {
    near(a.x, b.x, 1e-4);
    near(a.y, b.y, 1e-4);
}
fn near3(a: Vec3, b: Vec3) {
    near(a.x, b.x, 1e-4);
    near(a.y, b.y, 1e-4);
    near(a.z, b.z, 1e-4);
}

#[test]
fn ease_curves_start_at_zero_and_end_at_one() {
    use ease::*;
    let all: [Function; 22] = [
        linear, in_sine, out_sine, in_out_sine, in_quad, out_quad, in_out_quad, in_cubic, out_cubic, in_out_cubic,
        in_expo, out_expo, in_out_expo, in_back, out_back, in_out_back, in_elastic, out_elastic, in_out_elastic,
        in_bounce, out_bounce, in_out_bounce,
    ];
    for f in all {
        near(f(0.0), 0.0, 1e-4);
        near(f(1.0), 1.0, 1e-4);
        near(f(-3.0), 0.0, 1e-4);
        near(f(7.0), 1.0, 1e-4);
    }
    near(in_quad(0.5), 0.25, 1e-6);
    near(out_quad(0.5), 0.75, 1e-6);
    near(in_out_cubic(0.5), 0.5, 1e-6);
    assert!(out_back(0.7) > 1.0);
}

#[test]
fn tween_goes_from_start_to_end() {
    let mut t = Tween::new(10.0f32, 20.0, 2.0, ease::linear);
    near(t.value(), 10.0, 1e-6);
    t.update(1.0);
    near(t.progress(), 0.5, 1e-6);
    near(t.value(), 15.0, 1e-6);
    assert!(!t.done());
    t.update(5.0);
    assert!(t.done());
    near(t.value(), 20.0, 1e-6);
    t.start();
    near(t.value(), 10.0, 1e-6);
}

#[test]
fn tween_works_with_vectors_colors_and_retarget() {
    let mut slide = Tween::new(vec2(0.0, 0.0), vec2(100.0, 50.0), 1.0, ease::in_quad);
    slide.update(0.5);
    assert_eq!(slide.value(), vec2(25.0, 12.5));
    slide.retarget(vec2(0.0, 0.0));
    assert_eq!(slide.value(), vec2(25.0, 12.5));
    slide.update(1.0);
    assert_eq!(slide.value(), vec2(0.0, 0.0));
    let mut fade = Tween::new(colors::BLACK, colors::WHITE, 1.0, ease::linear);
    fade.update(0.5);
    near(fade.value().r, 0.5, 1e-6);
    let instant = Tween::new(1.0f32, 2.0, 0.0, ease::linear);
    assert!(instant.done());
    near(instant.value(), 2.0, 1e-6);
}

#[test]
fn functions_basics() {
    assert_eq!(clamp(7.0, 0.0, 5.0), 5.0);
    assert_eq!(clamp(-1.0, 0.0, 5.0), 0.0);
    assert_eq!(clamp(3.0, 0.0, 5.0), 3.0);
    assert_eq!(clamp(3.0, 5.0, 0.0), 5.0); // reversed bounds must not panic (f32::clamp would)
    assert_eq!(sign(-4.0), -1.0);
    assert_eq!(sign(0.0), 0.0);
    assert_eq!(sign(9.0), 1.0);
    near(lerp(10.0, 20.0, 0.25), 12.5, 1e-6);
    assert_eq!(lerp(vec2(0.0, 0.0), vec2(10.0, 20.0), 0.5), vec2(5.0, 10.0));
    near(inverse_lerp(10.0, 20.0, 15.0), 0.5, 1e-6);
    near(inverse_lerp(3.0, 3.0, 3.0), 0.0, 1e-6);
    near(remap(5.0, 0.0, 10.0, 100.0, 200.0), 150.0, 1e-4);
    near(smooth_step(-1.0), 0.0, 1e-6);
    near(smooth_step(0.5), 0.5, 1e-6);
    near(smooth_step(2.0), 1.0, 1e-6);
}

#[test]
fn functions_approach_never_overshoots() {
    near(approach(0.0, 10.0, 3.0), 3.0, 1e-6);
    near(approach(9.0, 10.0, 3.0), 10.0, 1e-6);
    near(approach(10.0, 0.0, 4.0), 6.0, 1e-6);
    assert_eq!(approach_vec2(vec2(0.0, 0.0), vec2(3.0, 4.0), 10.0), vec2(3.0, 4.0));
    let step = approach_vec2(vec2(0.0, 0.0), vec2(3.0, 4.0), 1.0);
    near(step.x, 0.6, 1e-5);
    near(step.y, 0.8, 1e-5);
}

#[test]
fn functions_damp_is_frame_rate_independent() {
    let once = damp(0.0f32, 100.0, 5.0, 0.2);
    let twice = damp(damp(0.0f32, 100.0, 5.0, 0.1), 100.0, 5.0, 0.1);
    near(once, twice, 1e-3);
    assert!(once > 0.0 && once < 100.0);
    near(damp(0.0f32, 100.0, 5.0, 0.0), 0.0, 1e-6);
}

#[test]
fn functions_wrap() {
    near(wrap(370.0, 0.0, 360.0), 10.0, 1e-4);
    near(wrap(-10.0, 0.0, 360.0), 350.0, 1e-4);
    near(wrap(360.0, 0.0, 360.0), 0.0, 1e-4);
    assert_eq!(wrap_i32(-1, 0, 5), 4);
    assert_eq!(wrap_i32(5, 0, 5), 0);
    assert_eq!(wrap_i32(12, 10, 13), 12);
    assert_eq!(wrap_i32(-7, 0, 3), 2);
}

#[test]
fn functions_vectors() {
    near(vec2(1.0, 2.0).dot(vec2(3.0, 4.0)), 11.0, 1e-6);
    near(vec2(1.0, 0.0).cross(vec2(0.0, 1.0)), 1.0, 1e-6);
    assert_eq!(vec3(1.0, 0.0, 0.0).cross(vec3(0.0, 1.0, 0.0)), vec3(0.0, 0.0, 1.0));
    near(vec2(3.0, 4.0).length(), 5.0, 1e-6);
    near(vec2(1.0, 1.0).distance(vec2(4.0, 5.0)), 5.0, 1e-6);
    near(vec2(10.0, -3.0).normalize().length(), 1.0, 1e-6);
    assert_eq!(Vec2::default().normalize(), Vec2::default());
    assert_eq!(Vec3::default().normalize(), Vec3::default());
    near(segment_distance(vec2(5.0, 3.0), vec2(0.0, 0.0), vec2(10.0, 0.0)), 3.0, 1e-5);
    near(segment_distance(vec2(-3.0, 4.0), vec2(0.0, 0.0), vec2(10.0, 0.0)), 5.0, 1e-5);
}

#[test]
fn functions_angles() {
    let down = vec2(1.0, 0.0).rotate(PI / 2.0);
    near(down.x, 0.0, 1e-6);
    near(down.y, 1.0, 1e-6);
    near(vec2(0.0, 1.0).angle(), PI / 2.0, 1e-6);
    let v = Vec2::from_angle(PI, 2.0);
    near(v.x, -2.0, 1e-6);
    near(v.y, 0.0, 1e-5);
    near(wrap_angle(3.0 * PI / 2.0), -PI / 2.0, 1e-5);
    near(wrap_angle(-3.0 * PI / 2.0), PI / 2.0, 1e-5);
    near(angle_difference(PI - 0.1, -PI + 0.1), 0.2, 1e-5);
}

#[test]
fn matrix_transforms_combine_right_to_left() {
    near2(Mat4::translate(vec3(10.0, 20.0, 0.0)).transform_point2(vec2(1.0, 2.0)), vec2(11.0, 22.0));
    near2(Mat4::scale(vec3(2.0, 3.0, 1.0)).transform_point2(vec2(1.0, 2.0)), vec2(2.0, 6.0));
    near2(Mat4::rotate_z(PI / 2.0).transform_point2(vec2(1.0, 0.0)), vec2(0.0, 1.0));
    let world = Mat4::translate(vec3(100.0, 0.0, 0.0)) * Mat4::rotate_z(PI / 2.0) * Mat4::scale(vec3(2.0, 2.0, 1.0));
    near2(world.transform_point2(vec2(1.0, 0.0)), vec2(100.0, 2.0));
    assert_eq!(Mat4::IDENTITY * world, world);
}

#[test]
fn matrix_ortho_maps_pixels_to_clip_space() {
    let projection = Mat4::ortho(0.0, 1280.0, 720.0, 0.0, -1.0, 1.0);
    near2(projection.transform_point2(vec2(0.0, 0.0)), vec2(-1.0, 1.0));
    near2(projection.transform_point2(vec2(1280.0, 720.0)), vec2(1.0, -1.0));
    near2(projection.transform_point2(vec2(640.0, 360.0)), vec2(0.0, 0.0));
    near(projection.transform_point(vec3(0.0, 0.0, -1.0)).z, 0.0, 1e-6);
    near(projection.transform_point(vec3(0.0, 0.0, 1.0)).z, 1.0, 1e-6);
}

#[test]
fn matrix_inverse_undoes_the_transform() {
    let world = Mat4::translate(vec3(30.0, -12.0, 5.0)) * Mat4::rotate_z(0.7) * Mat4::scale(vec3(3.0, 0.5, 2.0));
    let back = world * world.inverse();
    for i in 0..16 {
        near(back.m[i], Mat4::IDENTITY.m[i], 1e-5);
    }
    near2(world.inverse().transform_point2(world.transform_point2(vec2(7.0, -4.0))), vec2(7.0, -4.0));
    assert_eq!(Mat4::scale(vec3(0.0, 1.0, 1.0)).inverse(), Mat4::IDENTITY);
}

const UP: Vec3 = vec3(0.0, 1.0, 0.0);

#[test]
fn quat_rotates_vectors() {
    let left = Quat::from_axis_angle(UP, PI / 2.0);
    near3(left * vec3(0.0, 0.0, -1.0), vec3(-1.0, 0.0, 0.0));
    near3(Quat::from_axis_angle(vec3(0.0, 0.0, 1.0), PI / 2.0) * vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0));
    near3((left * left) * vec3(1.0, 0.0, 0.0), vec3(-1.0, 0.0, 0.0));
    near3(left.conjugate() * (left * vec3(1.0, 2.0, 3.0)), vec3(1.0, 2.0, 3.0));
    near3(Quat::IDENTITY * vec3(4.0, 5.0, 6.0), vec3(4.0, 5.0, 6.0));
}

#[test]
fn quat_matches_its_matrix() {
    let q = Quat::from_euler(0.3, 1.1, -0.4);
    let v = vec3(0.5, -2.0, 3.0);
    near3(Mat4::rotate(q).transform_point(v), q * v);
    near3(Mat4::rotate_y(0.7).transform_point(v), Quat::from_axis_angle(UP, 0.7) * v);
    near3(Mat4::rotate_x(0.7).transform_point(v), Quat::from_axis_angle(vec3(1.0, 0.0, 0.0), 0.7) * v);
    let t = Mat4::transform(vec3(1.0, 2.0, 3.0), q, Vec3::splat(2.0));
    near3(t.transform_point(v), q * (v * 2.0) + vec3(1.0, 2.0, 3.0));
    near3(t.transform_direction(vec3(1.0, 0.0, 0.0)), q * vec3(2.0, 0.0, 0.0));
}

#[test]
fn quat_slerp_goes_the_short_way() {
    let a = Quat::IDENTITY;
    let b = Quat::from_axis_angle(UP, PI / 2.0);
    let half = Quat::slerp(a, b, 0.5);
    near3(half * vec3(1.0, 0.0, 0.0), Quat::from_axis_angle(UP, PI / 4.0) * vec3(1.0, 0.0, 0.0));
    let negated = Quat::new(-b.x, -b.y, -b.z, -b.w);
    near3(Quat::slerp(a, negated, 0.5) * vec3(1.0, 0.0, 0.0), half * vec3(1.0, 0.0, 0.0));
    near3(Quat::slerp(a, b, 1.0) * vec3(0.0, 0.0, 1.0), b * vec3(0.0, 0.0, 1.0));
}

#[test]
fn quat_look_rotation_faces_the_direction() {
    for d in [vec3(1.0, 0.0, 0.0), vec3(0.0, 0.0, 1.0), vec3(1.0, 1.0, -1.0), vec3(0.0, -1.0, 0.01)] {
        let q = Quat::look_rotation(d, UP);
        near3(q * vec3(0.0, 0.0, -1.0), d.normalize());
    }
}

#[test]
fn perspective_and_look_at_put_points_on_screen() {
    let view = Mat4::look_at(vec3(0.0, 0.0, 5.0), Vec3::default(), UP);
    near3(view.transform_point(Vec3::default()), vec3(0.0, 0.0, -5.0));
    let both = Mat4::perspective(PI / 2.0, 1.0, 1.0, 10.0) * view;
    near3(both.transform_point(vec3(0.0, 0.0, 4.0)), Vec3::default());
    near(both.transform_point(vec3(0.0, 0.0, -5.0)).z, 1.0, 1e-4);
    near(both.transform_point(vec3(1.0, 0.0, 4.0)).x, 1.0, 1e-4);
    near(both.transform_point(vec3(0.0, 1.0, 4.0)).y, 1.0, 1e-4);
}

#[test]
fn random_is_deterministic() {
    let (mut a, mut b, mut c) = (Random::new(42), Random::new(42), Random::new(43));
    let mut differs = false;
    for _ in 0..100 {
        let x = a.next_u32();
        assert_eq!(x, b.next_u32());
        differs |= x != c.next_u32();
    }
    assert!(differs);
    // Same known values as the C++ version: replays and daily seeds must not change.
    let mut known = Random::new(12345);
    assert_eq!(known.next_u32(), 2251339066);
    assert_eq!(known.next_u32(), 380381740);
}

#[test]
fn random_ranges() {
    let mut r = Random::new(7);
    let mut seen = [0; 4];
    for _ in 0..4000 {
        let u = r.unit();
        assert!((0.0..1.0).contains(&u));
        let f = r.range(-2.0, 3.0);
        assert!((-2.0..3.0).contains(&f));
        let n = r.int(3, 6);
        assert!((3..=6).contains(&n));
        seen[(n - 3) as usize] += 1;
    }
    for count in seen {
        assert!(count > 800 && count < 1200);
    }
    assert_eq!(r.int(5, 5), 5);
    assert_eq!(r.int(9, 2), 9);
    let _ = r.int(i32::MIN, i32::MAX);
    assert!(!r.chance(0.0));
    assert!(r.chance(1.0));
}

#[test]
fn random_pick_shuffle_and_directions() {
    let mut r = Random::new(99);
    let items: Vec<i32> = (1..=8).collect();
    let picked = *r.pick(&items).unwrap();
    assert!((1..=8).contains(&picked));
    assert!(r.pick::<i32>(&[]).is_none());
    let mut shuffled = items.clone();
    r.shuffle(&mut shuffled);
    assert_ne!(shuffled, items);
    shuffled.sort();
    assert_eq!(shuffled, items);
    for _ in 0..100 {
        near(r.direction().length(), 1.0, 1e-5);
        assert!(r.in_circle(3.0).length() <= 3.0 + 1e-5);
    }
}

#[test]
fn noise_is_smooth_and_bounded() {
    let mut x = -50.0f32;
    while x < 50.0 {
        let n = noise_1d(x, 3);
        assert!((-1.0..=1.0).contains(&n));
        assert!((noise_1d(x + 0.001, 3) - n).abs() < 0.01);
        assert_eq!(noise_1d(x, 3), n);
        x += 0.37;
    }
    assert_ne!(noise_1d(10.5, 1), noise_1d(10.5, 2));
}

#[test]
fn rect_edges_and_contains() {
    let r = Rect::new(10.0, 20.0, 100.0, 50.0);
    near(r.right(), 110.0, 1e-6);
    near(r.bottom(), 70.0, 1e-6);
    assert_eq!(r.center(), vec2(60.0, 45.0));
    assert!(r.contains(vec2(10.0, 20.0)));
    assert!(!r.contains(vec2(110.0, 45.0)));
    assert!(r.contains_rect(&Rect::new(20.0, 30.0, 10.0, 10.0)));
    assert_eq!(Rect::from_center(vec2(50.0, 50.0), vec2(20.0, 10.0)), Rect::new(40.0, 45.0, 20.0, 10.0));
    assert_eq!(Rect::from_corners(vec2(30.0, 5.0), vec2(10.0, 25.0)), Rect::new(10.0, 5.0, 20.0, 20.0));
}

#[test]
fn rect_overlaps_and_intersection() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(a.overlaps(&Rect::new(5.0, 5.0, 10.0, 10.0)));
    assert!(!a.overlaps(&Rect::new(10.0, 0.0, 10.0, 10.0)));
    assert_eq!(a.intersection(&Rect::new(5.0, 5.0, 10.0, 10.0)), Rect::new(5.0, 5.0, 5.0, 5.0));
    assert_eq!(a.intersection(&Rect::new(20.0, 20.0, 5.0, 5.0)), Rect::default());
    assert_eq!(a.expand(2.0), Rect::new(-2.0, -2.0, 14.0, 14.0));
    assert_eq!(a.expand(-10.0), Rect::new(5.0, 5.0, 0.0, 0.0));
    assert_eq!(a.clamp(vec2(-5.0, 15.0)), vec2(0.0, 10.0));
}

#[test]
fn circle_tests() {
    let c = Circle::new(Vec2::default(), 5.0);
    assert!(c.contains(vec2(3.0, 4.0)));
    assert!(!c.contains(vec2(4.0, 4.0)));
    assert!(c.overlaps(&Circle::new(vec2(9.0, 0.0), 5.0)));
    assert!(!c.overlaps(&Circle::new(vec2(10.0, 0.0), 5.0)));
    assert!(c.overlaps_rect(&Rect::new(4.0, -1.0, 10.0, 2.0)));
    assert!(!c.overlaps_rect(&Rect::new(4.0, 4.0, 10.0, 10.0)));
    assert_eq!(c.bounds(), Rect::new(-5.0, -5.0, 10.0, 10.0));
}

#[test]
fn vector_arithmetic() {
    let mut a = vec2(1.0, 2.0);
    let b = vec2(3.0, 5.0);
    assert_eq!(a + b, vec2(4.0, 7.0));
    assert_eq!(b - a, vec2(2.0, 3.0));
    assert_eq!(a * b, vec2(3.0, 10.0));
    assert_eq!(a * 2.0, vec2(2.0, 4.0));
    assert_eq!(2.0 * a, vec2(2.0, 4.0));
    assert_eq!(b / 2.0, vec2(1.5, 2.5));
    assert_eq!(-a, vec2(-1.0, -2.0));
    a += b;
    a *= 0.5;
    assert_eq!(a, vec2(2.0, 3.5));
    assert_eq!(Vec2::splat(3.0), vec2(3.0, 3.0));
}

#[test]
fn vectors_are_const_and_convertible() {
    const V: Vec3 = vec3(1.0, 2.0, 3.0);
    assert_eq!(V.xy(), vec2(1.0, 2.0));
    assert_eq!(vec2(1.0, 2.0).extend(3.0), V);
    let w = V.extend(4.0);
    assert_eq!(w.xyz(), V);
    assert_eq!(vec3(1.0, 2.0, 3.0) * Vec3::splat(2.0), vec3(2.0, 4.0, 6.0));
    assert_eq!(vec4(1.0, 2.0, 3.0, 4.0) + Vec4::splat(1.0), vec4(2.0, 3.0, 4.0, 5.0));
}
