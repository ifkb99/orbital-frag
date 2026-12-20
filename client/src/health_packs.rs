//! Shows where the health packs are, and which ones are there right now.

use bevy::{light::NotShadowCaster, prelude::*};
use orbifrag_core::{
    health_packs::HealthPacks, map::Map, player::RADIUS, simulation::CurrentTick, tuning::Tuning,
};

use crate::astronaut::{Glow, Glows};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, (place_packs, show_packs).chain());
}

/// One of the places, in the order of the map.
#[derive(Component)]
struct Pack(usize);

/// The part that's gone for a while.
#[derive(Component)]
struct Contents;

/// The plate below stays, so you can see where to wait for the next one.
fn place_packs(
    mut commands: Commands,
    old: Query<Entity, With<Pack>>,
    map: Res<Map>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    glows: Res<Glows>,
    mut last: Local<Option<Vec<Transform>>>,
) {
    if !map.is_changed() {
        return;
    }
    let places: Vec<_> = (map.health.iter())
        .map(|place| {
            let up = map.up(place);
            Transform::from_translation(map.standing(place) - up * RADIUS)
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, up))
        })
        .collect();
    if last.as_ref() == Some(&places) {
        return;
    }
    for old in &old {
        commands.entity(old).despawn();
    }
    let red = materials.add(StandardMaterial {
        base_color: LinearRgba::rgb(1.0, 0.1, 0.22).into(),
        unlit: true,
        ..default()
    });
    let metal = materials.add(StandardMaterial {
        base_color: LinearRgba::rgb(0.25, 0.1, 0.12).into(),
        perceptual_roughness: 0.6,
        ..default()
    });
    let bar = meshes.add(Cuboid::new(0.95, 0.32, 0.32));
    let plate = meshes.add(Cylinder::new(0.8, 0.12));
    for (which, place) in places.iter().enumerate() {
        commands
            .spawn((Pack(which), *place, Visibility::Hidden))
            .with_children(|pack| {
                pack.spawn((Mesh3d(plate.clone()), MeshMaterial3d(metal.clone())));
                let contents = (
                    Contents,
                    Transform::from_translation(Vec3::Y * RADIUS),
                    Visibility::default(),
                );
                pack.spawn(contents).with_children(|contents| {
                    let cross = [Quat::IDENTITY, Quat::from_rotation_z(90_f32.to_radians())];
                    for turn in cross {
                        contents.spawn((
                            Mesh3d(bar.clone()),
                            MeshMaterial3d(red.clone()),
                            Transform::from_rotation(turn),
                            NotShadowCaster,
                        ));
                    }
                    contents.spawn((
                        Glow { size: 1.5 },
                        Mesh3d(glows.spot.clone()),
                        MeshMaterial3d(glows.health.clone()),
                        Transform::default(),
                        NotShadowCaster,
                    ));
                });
            });
    }
    *last = Some(places);
}

fn show_packs(
    packs: Option<Single<&HealthPacks>>,
    mut places: Query<(&Pack, &mut Visibility)>,
    mut contents: Query<
        (&ChildOf, &mut Transform, &mut Visibility),
        (With<Contents>, Without<Pack>),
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
    for (_, mut visibility) in &mut places {
        // There are none in the menu either.
        visibility.set_if_neq(shown(packs.is_some() && tuning.health_pack > 0.0));
    }
    let Some(packs) = packs else {
        return;
    };
    let seconds = time.elapsed_secs();
    for (parent, mut transform, mut visibility) in &mut contents {
        if let Ok((Pack(which), _)) = places.get(parent.parent()) {
            visibility.set_if_neq(shown(packs.is_there(*which, *tick)));
            transform.rotation = Quat::from_rotation_y(seconds * 1.5 + *which as f32);
            transform.translation.y = RADIUS + (seconds * 2.0 + *which as f32).sin() * 0.08;
        }
    }
}
