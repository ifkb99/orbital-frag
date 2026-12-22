//! Shows where the items are, and which ones are there right now.

use bevy::{light::NotShadowCaster, prelude::*};
use orbifrag_core::{
    items::{Item, Items},
    map::Map,
    player::RADIUS,
    simulation::CurrentTick,
    tuning::Tuning,
};

use crate::astronaut::{Glow, Glows};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, (place_items, show_items).chain());
}

/// Red for health, blue for armor, and the jump pak's own orange and a green for its
/// upgrades. On the HUD too.
pub fn color(item: Item) -> LinearRgba {
    match item {
        Item::Health => LinearRgba::rgb(1.0, 0.1, 0.22),
        Item::Armor => LinearRgba::rgb(0.08, 0.35, 1.0),
        Item::Charge => LinearRgba::rgb(1.0, 0.45, 0.03),
        Item::Refill => LinearRgba::rgb(0.1, 1.0, 0.3),
    }
}

/// One of the places, in the order of the map.
#[derive(Component)]
struct Spot(Item, usize);

/// The part that's gone for a while.
#[derive(Component)]
struct Contents;

/// Of light, over the rare ones, so that you see from anywhere where they are.
pub const BEAM: f32 = 60.0;

/// Brightest at the bottom, and nothing at all at the top. Its light is added to what's behind
/// it, so darker means fainter.
pub fn beam() -> Mesh {
    let mesh = Cylinder::new(0.18, BEAM)
        .mesh()
        .segments(16)
        .without_caps()
        .build();
    let corners = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|it| it.as_float3())
        .expect("every cylinder has corners");
    let colors: Vec<[f32; 4]> = (corners.iter())
        .map(|[_, y, _]| {
            let left = (0.5 - y / BEAM).clamp(0.0, 1.0);
            let light = left * left;
            [light, light, light, 1.0]
        })
        .collect();
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

/// The plate below stays, so you can see where to wait for the next one.
fn place_items(
    mut commands: Commands,
    old: Query<Entity, With<Spot>>,
    map: Res<Map>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    glows: Res<Glows>,
    mut last: Local<Option<[Vec<Transform>; 4]>>,
) {
    if !map.is_changed() {
        return;
    }
    let places = Item::ALL.map(|item| {
        (map.places(item).iter())
            .map(|place| {
                let up = map.up(place);
                Transform::from_translation(map.standing(place) - up * RADIUS)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, up))
            })
            .collect::<Vec<_>>()
    });
    if last.as_ref() == Some(&places) {
        return;
    }
    for old in &old {
        commands.entity(old).despawn();
    }
    let plate = meshes.add(Cylinder::new(0.8, 0.12));
    let quarter = 90_f32.to_radians();
    for (item, places) in Item::ALL.into_iter().zip(&places) {
        let bright = materials.add(StandardMaterial {
            base_color: color(item).into(),
            unlit: true,
            ..default()
        });
        let metal = materials.add(StandardMaterial {
            base_color: (color(item) * 0.15 + LinearRgba::rgb(0.1, 0.1, 0.1)).into(),
            perceptual_roughness: 0.6,
            ..default()
        });
        let shapes = match item {
            // A cross.
            Item::Health => {
                let bar = meshes.add(Cuboid::new(0.95, 0.32, 0.32));
                let turns = [Quat::IDENTITY, Quat::from_rotation_z(quarter)];
                turns
                    .map(|turn| (bar.clone(), Transform::from_rotation(turn)))
                    .to_vec()
            }
            // A thick six-sided plate, standing up.
            Item::Armor => {
                let shield = meshes.add(Extrusion::new(RegularPolygon::new(0.52, 6), 0.22));
                vec![(shield, Transform::default())]
            }
            // The two tanks of a jump pak.
            Item::Charge => {
                let tank = meshes.add(Capsule3d::new(0.2, 0.5));
                [-0.25, 0.25]
                    .map(|x| (tank.clone(), Transform::from_xyz(x, 0.0, 0.0)))
                    .to_vec()
            }
            // One tank, with a ring around it.
            Item::Refill => {
                let tank = meshes.add(Capsule3d::new(0.17, 0.5));
                let ring = meshes.add(Torus::new(0.38, 0.52));
                vec![(tank, Transform::default()), (ring, Transform::default())]
            }
        };
        let beam = item.is_rare().then(|| meshes.add(beam()));
        for (which, place) in places.iter().enumerate() {
            commands
                .spawn((Spot(item, which), *place, Visibility::Hidden))
                .with_children(|spot| {
                    spot.spawn((Mesh3d(plate.clone()), MeshMaterial3d(metal.clone())));
                    let contents = (
                        Contents,
                        Transform::from_translation(Vec3::Y * RADIUS),
                        Visibility::default(),
                    );
                    spot.spawn(contents).with_children(|contents| {
                        for (shape, place) in &shapes {
                            contents.spawn((
                                Mesh3d(shape.clone()),
                                MeshMaterial3d(bright.clone()),
                                *place,
                                NotShadowCaster,
                            ));
                        }
                        let light = glows.items[item as usize].clone();
                        contents.spawn((
                            Glow {
                                size: if item.is_rare() { 3.0 } else { 1.5 },
                            },
                            Mesh3d(glows.spot.clone()),
                            MeshMaterial3d(light.clone()),
                            Transform::default(),
                            NotShadowCaster,
                        ));
                        if let Some(beam) = &beam {
                            contents.spawn((
                                Mesh3d(beam.clone()),
                                MeshMaterial3d(light),
                                Transform::from_translation(Vec3::Y * BEAM / 2.0),
                                NotShadowCaster,
                            ));
                        }
                    });
                });
        }
    }
    *last = Some(places);
}

fn show_items(
    items: Option<Single<&Items>>,
    mut spots: Query<(&Spot, &mut Visibility)>,
    mut contents: Query<
        (&ChildOf, &mut Transform, &mut Visibility),
        (With<Contents>, Without<Spot>),
    >,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
    time: Res<Time>,
) {
    let shown = |yes| {
        if yes {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    };
    for (Spot(item, _), mut visibility) in &mut spots {
        // There are none in the menu either.
        visibility.set_if_neq(shown(items.is_some() && item.exists(&tuning)));
    }
    let Some(items) = items else {
        return;
    };
    let seconds = time.elapsed_secs();
    for (parent, mut transform, mut visibility) in &mut contents {
        if let Ok((Spot(item, which), _)) = spots.get(parent.parent()) {
            visibility.set_if_neq(shown(items.is_there(*item, *which, *tick)));
            transform.rotation = Quat::from_rotation_y(seconds * 1.5 + *which as f32);
            transform.translation.y = RADIUS + (seconds * 2.0 + *which as f32).sin() * 0.08;
        }
    }
}
