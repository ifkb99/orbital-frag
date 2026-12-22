//! The surface of an asteroid: a ball, or a ball that's stretched and flattened, like a
//! skipping stone. Everything that asks about its shape asks here.
//!
//! Down is always towards the nearest point of the ground. A ball's is below you, and for a
//! stretched one it takes a few steps to find. Only +, -, *, / and square roots, so every
//! computer finds the same.

use avian3d::{
    parry::{
        bounding_volume::{Aabb, BoundingSphere},
        mass_properties::MassProperties,
        query::{PointProjection, PointQuery, Ray, RayCast, RayIntersection},
        shape::{FeatureId, Shape, ShapeType, SharedShape, SupportMap, TypedShape},
    },
    prelude::*,
};
use bevy::prelude::*;

/// All places are measured from the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    /// Of a ball with as much in it. How far the pull reaches depends on this.
    pub radius: f32,
    /// From the middle to the surface along X, Y and Z.
    half: Vec3,
}

impl Ground {
    pub fn ball(radius: f32) -> Self {
        Self {
            radius,
            half: Vec3::splat(radius),
        }
    }

    /// A ball of this radius, made this many times as long along X, Y and Z.
    pub fn stretched(radius: f32, stretch: Vec3) -> Self {
        if stretch == Vec3::ONE {
            return Self::ball(radius);
        }
        Self {
            // Rounded, because not every computer takes cube roots alike.
            radius: (radius * stretch.element_product().cbrt() * 1e3).round() / 1e3,
            half: radius * stretch,
        }
    }

    pub fn is_ball(&self) -> bool {
        self.half == Vec3::splat(self.radius)
    }

    /// Nothing of it is further from the middle.
    pub fn reach(&self) -> f32 {
        self.half.max_element()
    }

    /// Which way is up at a place, and how high it is. Less than 0 is inside.
    pub fn above(&self, place: Vec3) -> (Vec3, f32) {
        if self.is_ball() {
            let (up, distance) = place.normalize_and_length();
            let up = if up == Vec3::ZERO { Vec3::Y } else { up };
            return (up, distance - self.radius);
        }
        let nearest = self.nearest(place);
        let up = self.up_at(nearest);
        (up, (place - nearest).dot(up))
    }

    pub fn height(&self, place: Vec3) -> f32 {
        if self.is_ball() {
            place.length() - self.radius
        } else {
            self.above(place).1
        }
    }

    /// The point of the ground that's closest.
    pub fn nearest(&self, place: Vec3) -> Vec3 {
        /// It's as exact as the numbers can be after 8.
        const STEPS: usize = 12;

        if self.is_ball() {
            return place.normalize_or(Vec3::Y) * self.radius;
        }
        // The way there is straight up from the ground, which leaves a single number to
        // find. All eight corners are the same, so this looks at only one of them.
        let (corner, squares) = (place.abs(), self.half * self.half);
        // From here on every step gets closer and none goes too far.
        let mut number = (self.half * corner - squares).max_element();
        for _ in 0..STEPS {
            let below = (squares + number).max(Vec3::splat(1e-3));
            let parts = self.half * corner / below;
            let off = parts.length_squared() - 1.0;
            let slope = 2.0 * (parts * parts / below).element_sum();
            if off <= 1e-7 || slope <= 0.0 {
                break;
            }
            number += off / slope;
        }
        let nearest = squares * corner / (squares + number).max(Vec3::splat(1e-3));
        // Exactly on the ground, also from deep inside, where the nearest point isn't clear.
        self.point(self.on_ball(nearest.copysign(place)))
    }

    /// Straight up from a point of the ground.
    pub fn up_at(&self, point: Vec3) -> Vec3 {
        (point / (self.half * self.half)).normalize_or(Vec3::Y)
    }

    /// The point of the ground that this direction ends up at, when a ball is stretched into
    /// this shape.
    pub fn point(&self, on_ball: Vec3) -> Vec3 {
        self.half * on_ball
    }

    /// The other way around, for a point of the ground.
    pub fn on_ball(&self, point: Vec3) -> Vec3 {
        (point / self.half).normalize_or(Vec3::Y)
    }

    /// How many square metres of ground are around there, compared with other directions.
    pub fn spread(&self, on_ball: Vec3) -> f32 {
        self.half.element_product() * (on_ball / self.half).length()
    }

    /// Which way to go along the ground, from above it, to get to another place. On something
    /// flat, whatever is right below you is as far away as can be, and the way there leads
    /// over the edge.
    pub fn towards(&self, from: Vec3, to: Vec3) -> Vec3 {
        let (up, _) = self.above(from);
        if self.is_ball() {
            return (to - from).reject_from(up).normalize_or_zero();
        }
        let (from, to) = (self.on_ball(from), self.on_ball(to));
        (self.point(to.reject_from(from)))
            .reject_from(up)
            .normalize_or_zero()
    }

    /// The ball that curves away as much as the ground does this far around a point. Things
    /// that are built there have to reach down as far as it does.
    pub fn curve(&self, point: Vec3, around: f32) -> f32 {
        if self.is_ball() {
            return self.radius;
        }
        let up = self.up_at(point);
        let (right, ahead) = up.any_orthonormal_pair();
        let most = (0..16)
            .map(|i| {
                let (sin, cos) = (i as f32 * std::f32::consts::TAU / 16.0).sin_cos();
                let there = point + (right * cos + ahead * sin) * around;
                let from = there + up * self.reach();
                (self.meets(from, -up)).map_or(around, |it| (it - self.reach()).min(around))
            })
            .fold(0.0, f32::max);
        // A little more, for what's in between.
        ((around * around + most * most) / (2.0 * most.max(1e-3)) * 0.95).max(1.0)
    }

    /// How far along a line, with a direction that's 1 long, the ground begins. 0 from inside.
    pub fn meets(&self, from: Vec3, direction: Vec3) -> Option<f32> {
        if self.is_ball() {
            return meets_ball(from, direction, self.radius);
        }
        // As if both were squeezed back into a ball of radius 1.
        let (from, way) = (from / self.half, direction / self.half);
        let outside = from.length_squared() - 1.0;
        if outside <= 0.0 {
            return Some(0.0);
        }
        let (along, square) = (-from.dot(way), way.length_squared());
        let reach = along * along - square * outside;
        (along > 0.0 && reach >= 0.0).then(|| (along - reach.sqrt()) / square)
    }

    /// With this much more on every side.
    pub fn thicker(&self, by: f32) -> Self {
        Self {
            radius: self.radius + by,
            half: self.half + by,
        }
    }

    /// Metres along the ground from one point of it to another, more or less.
    pub fn way_around(&self, from: Vec3, to: Vec3) -> f32 {
        const PIECES: usize = 4;

        if self.is_ball() {
            return from.angle_between(to) * self.radius;
        }
        let (from, to) = (self.on_ball(from), self.on_ball(to));
        let mut last = self.point(from);
        let mut way = 0.0;
        // Halfway around it could be either side, so it takes one.
        let turn = Quat::from_rotation_arc(from, to);
        for i in 1..=PIECES {
            let next = Quat::IDENTITY.slerp(turn, i as f32 / PIECES as f32) * from;
            let next = self.point(next);
            way += last.distance(next);
            last = next;
        }
        way
    }

    pub fn collider(&self) -> Collider {
        if self.is_ball() {
            Collider::sphere(self.radius)
        } else {
            SharedShape::new(Stretched(*self)).into()
        }
    }
}

/// The same for a ball around the start of the line's coordinates.
fn meets_ball(from: Vec3, direction: Vec3, radius: f32) -> Option<f32> {
    let along = -from.dot(direction);
    let outside = from.length_squared() - radius * radius;
    if outside <= 0.0 {
        return Some(0.0);
    }
    let reach = along * along - outside;
    (along > 0.0 && reach >= 0.0).then(|| along - reach.sqrt())
}

/// Tells the physics engine about the exact shape. Built from flat faces instead, it's off by
/// centimetres, and every question takes hundreds of times as long.
#[derive(Clone)]
struct Stretched(Ground);

const FACE: FeatureId = FeatureId::Face(0);

impl PointQuery for Stretched {
    fn project_local_point(&self, place: Vec3, solid: bool) -> PointProjection {
        let inside = (place / self.0.half).length_squared() <= 1.0;
        if inside && solid {
            PointProjection::new(true, place)
        } else {
            PointProjection::new(inside, self.0.nearest(place))
        }
    }

    fn project_local_point_and_get_feature(&self, place: Vec3) -> (PointProjection, FeatureId) {
        (self.project_local_point(place, false), FACE)
    }
}

impl RayCast for Stretched {
    fn cast_local_ray_and_get_normal(
        &self,
        ray: &Ray,
        most: f32,
        solid: bool,
    ) -> Option<RayIntersection> {
        let half = self.0.half;
        let (from, way) = (ray.origin / half, ray.dir / half);
        let (along, square) = (-from.dot(way), way.length_squared());
        let outside = from.length_squared() - 1.0;
        if outside <= 0.0 && solid {
            return Some(RayIntersection::new(0.0, Vec3::ZERO, FACE));
        }
        let reach = along * along - square * outside;
        if reach < 0.0 || square <= 0.0 {
            return None;
        }
        // From inside, it's where the line gets out.
        let side = if outside > 0.0 { 1.0 } else { -1.0 };
        let far = (along - side * reach.sqrt()) / square;
        (0.0..=most).contains(&far).then(|| {
            let up = self.0.up_at(ray.origin + ray.dir * far);
            RayIntersection::new(far, up * side, FACE)
        })
    }
}

impl SupportMap for Stretched {
    fn local_support_point(&self, direction: Vec3) -> Vec3 {
        let half = self.0.half;
        half * (half * direction).normalize_or(Vec3::Y)
    }
}

impl Shape for Stretched {
    fn compute_local_aabb(&self) -> Aabb {
        Aabb::new(-self.0.half, self.0.half)
    }

    fn compute_local_bounding_sphere(&self) -> BoundingSphere {
        BoundingSphere::new(Vec3::ZERO, self.0.reach())
    }

    fn clone_dyn(&self) -> Box<dyn Shape> {
        Box::new(self.clone())
    }

    fn scale_dyn(&self, scale: Vec3, _: u32) -> Option<Box<dyn Shape>> {
        let ground = Ground {
            radius: self.0.radius * scale.element_product().abs().cbrt(),
            half: self.0.half * scale.abs(),
        };
        Some(Box::new(Self(ground)))
    }

    /// Never matters, because asteroids don't move.
    fn mass_properties(&self, density: f32) -> MassProperties {
        MassProperties::from_ball(density, self.0.radius)
    }

    fn shape_type(&self) -> ShapeType {
        ShapeType::Custom
    }

    fn as_typed_shape(&self) -> TypedShape<'_> {
        TypedShape::Custom(self)
    }

    fn ccd_thickness(&self) -> f32 {
        self.0.half.min_element()
    }

    fn ccd_angular_thickness(&self) -> f32 {
        std::f32::consts::PI
    }

    fn is_convex(&self) -> bool {
        true
    }

    fn as_support_map(&self) -> Option<&dyn SupportMap> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPES: [Vec3; 4] = [
        Vec3::new(3.1, 1.0, 1.9),
        Vec3::new(0.3, 1.0, 1.0),
        Vec3::new(1.0, 4.0, 1.0),
        Vec3::new(4.0, 0.3, 1.0),
    ];

    /// All over a ball, evenly.
    fn directions(count: usize) -> impl Iterator<Item = Vec3> + Clone {
        (0..count).map(move |i| {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / count as f32;
            let (sin, cos) = (i as f32 * 2.4).sin_cos();
            Vec3::new(cos * (1.0 - y * y).sqrt(), y, sin * (1.0 - y * y).sqrt())
        })
    }

    #[test]
    fn down_is_the_nearest_ground_from_everywhere() {
        for stretch in SHAPES {
            let ground = Ground::stretched(20.0, stretch);
            for on_ball in directions(3000) {
                let point = ground.point(on_ball);
                let up = ground.up_at(point);
                for height in [0.0, 0.9, 5.0, 60.0, 400.0] {
                    let (found, high) = ground.above(point + up * height);
                    let near = 1e-3 + height * 2e-5;
                    assert!(
                        (high - height).abs() < near,
                        "{stretch}: {high}, not {height}"
                    );
                    assert!(found.dot(up) > 0.99999, "{stretch} at {height} m: {found}");
                }
            }
        }
    }

    #[test]
    fn nothing_goes_wrong_inside() {
        for stretch in SHAPES {
            let ground = Ground::stretched(20.0, stretch);
            let mut places = vec![Vec3::ZERO];
            for direction in directions(300).chain([Vec3::X, Vec3::Y, Vec3::Z]) {
                places.extend([0.01, 0.3, 0.7, 0.99].map(|part| ground.point(direction) * part));
            }
            for place in places {
                let (up, height) = ground.above(place);
                assert!((up.length() - 1.0).abs() < 1e-4, "{up} at {place}");
                assert!(height < 0.0 && height.is_finite(), "{height} at {place}");
            }
        }
    }

    #[test]
    fn lines_meet_the_ground_where_the_physics_engine_says() {
        for stretch in SHAPES {
            let ground = Ground::stretched(20.0, stretch);
            let collider = ground.collider();
            let mut hits = 0;
            for (from, to) in directions(1000).zip(directions(777).cycle()) {
                let (from, to) = (from * 150.0, ground.point(to) * 1.3);
                let way = (to - from).normalize();
                let ours = ground.meets(from, way);
                let theirs = collider.cast_ray(Vec3::ZERO, Quat::IDENTITY, from, way, 1e3, true);
                assert_eq!(ours.is_some(), theirs.is_some(), "{from} to {to}");
                if let (Some(ours), Some((theirs, normal))) = (ours, theirs) {
                    hits += 1;
                    assert!((ours - theirs).abs() < 0.01);
                    let (up, height) = ground.above(from + way * ours);
                    assert!(height.abs() < 0.01 && up.dot(normal) > 0.999);
                }
            }
            assert!(hits > 300, "only {hits} hits");
        }
    }

    #[test]
    fn the_way_to_the_underside_leads_over_the_edge() {
        let ground = Ground::stretched(20.0, Vec3::new(3.1, 1.0, 1.9));
        // Right of the middle on top, and to a place below that's a little further left.
        let (from, to) = (Vec3::new(20.0, 21.0, 0.0), Vec3::new(18.0, -21.0, 0.0));
        assert!(
            ground.towards(from, to).x > 0.9,
            "goes around the wrong way"
        );
        let way = ground.way_around(from, to);
        assert!((80.0..140.0).contains(&way), "{way} m");
        // On the same side it's simply straight ahead.
        let near = Vec3::new(5.0, 21.0, 0.0);
        assert!(ground.towards(from, near).x < -0.9);
        assert!((13.0..17.0).contains(&ground.way_around(from, near)));
    }

    #[test]
    fn a_ball_stays_a_ball() {
        let ball = Ground::stretched(30.0, Vec3::ONE);
        assert_eq!(ball, Ground::ball(30.0));
        assert_eq!(ball.above(Vec3::X * 40.0), (Vec3::X, 10.0));
        assert_eq!(ball.curve(Vec3::X * 30.0, 5.0), 30.0);
        // Halfway around, on both.
        let half = std::f32::consts::PI * 30.0;
        assert!((ball.way_around(Vec3::X * 30.0, Vec3::NEG_X * 30.0) - half).abs() < 0.01);
        let nearly = Ground::stretched(30.0, Vec3::new(1.0, 1.0001, 1.0));
        let way = nearly.way_around(Vec3::X * 30.0, Vec3::NEG_X * 30.0);
        assert!((way / half - 1.0).abs() < 0.05, "{way}, not {half}");
    }
}
