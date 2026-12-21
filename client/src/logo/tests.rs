//! The logo as SVG files for the web page, which the browser animates by itself, and checks
//! of the drawing.

use std::{fmt::Write, path::Path};

use super::*;

/// A number for SVG, as short as it can be.
fn number(value: f32) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn path(points: &[Vec2]) -> String {
    let mut d = String::new();
    for (index, point) in points.iter().enumerate() {
        let letter = if index == 0 { 'M' } else { 'L' };
        write!(d, "{letter}{},{}", number(point.x), number(point.y)).unwrap();
    }
    d
}

/// Drawn by SVG with no fill and miter joins, as egui draws them.
fn element(mark: &Mark) -> String {
    match mark {
        Mark::Line {
            points,
            closed,
            caps,
            width,
            color,
            opacity,
        } => {
            let close = if *closed { "Z" } else { "" };
            let round = if caps.contains(&true) {
                r#" stroke-linecap="round""#
            } else {
                ""
            };
            let faint = if *opacity < 1.0 {
                format!(r#" stroke-opacity="{}""#, number(*opacity))
            } else {
                String::new()
            };
            format!(
                r#"<path d="{}{close}" stroke="{}" stroke-width="{}"{faint}{round}/>"#,
                path(points),
                hex(*color),
                number(*width)
            )
        }
        Mark::Disc {
            center,
            radius,
            color,
            opacity,
        } => {
            let faint = if *opacity < 1.0 {
                format!(r#" fill-opacity="{}""#, number(*opacity))
            } else {
                String::new()
            };
            format!(
                r#"<circle cx="{}" cy="{}" r="{}" fill="{}"{faint}/>"#,
                number(center.x),
                number(center.y),
                number(*radius),
                hex(*color)
            )
        }
    }
}

fn elements(marks: &[Mark]) -> String {
    marks.iter().map(element).collect::<Vec<_>>().join("\n")
}

fn lit(tubes: &[Tube]) -> String {
    let mut marks = Vec::new();
    light(tubes, &mut marks);
    elements(&marks)
}

/// How long it takes, as SMIL wants it.
fn timing(start: f32) -> String {
    let start = if start == 0.0 {
        String::new()
    } else {
        format!(r#" begin="{}s""#, number(-start))
    };
    format!(r#"dur="{}s"{start} repeatCount="indefinite""#, number(LOOP))
}

/// Half of the plane of the disk, to cut what's behind the hole from what's in front.
fn half(front: bool) -> String {
    let (near, far) = if front { (0.0, 20.0) } else { (-20.0, 0.0) };
    let corners = [
        vec2(-20.0, near),
        vec2(20.0, near),
        vec2(20.0, far),
        vec2(-20.0, far),
    ];
    let corners = corners.map(|corner| CENTER + Rot2::radians(TILT) * corner);
    let id = if front { "front" } else { "back" };
    format!(
        r#"<clipPath id="{id}"><path d="{}Z"/></clipPath>"#,
        path(&corners)
    )
}

/// The streaks of every ring on one half: a dashed ring each, whose dashes move.
fn moving_streaks() -> String {
    let mut svg = String::new();
    let gap = 1.0 / STREAKS as f32 - STREAK;
    for (width, opacity, core) in LAYERS {
        for ring in &RINGS {
            let (points, _) = ring_path(ring);
            let neon = ring.neon;
            let color = if core { neon.core } else { neon.glow };
            let opacity = (opacity * ring.brightness).min(1.0);
            // Dashes start where the line does. Moved this far back, the middle of one
            // is at the start, where `streaks` puts it.
            let start = STREAK / 2.0;
            let end = start - ring.speed / STREAKS as f32;
            writeln!(
                svg,
                r#"<path d="{}" pathLength="1" stroke="{}" stroke-width="{}" stroke-opacity="{}" stroke-linecap="round" stroke-dasharray="{} {}"><animate attributeName="stroke-dashoffset" values="{};{}" {}/></path>"#,
                path(&points),
                hex(color),
                number(width * 0.75),
                number(opacity),
                number(STREAK),
                number(gap),
                number(start),
                number(end),
                timing(0.0)
            )
            .unwrap();
        }
    }
    svg
}

/// The specks, each with its fall written out, on one half.
fn falling_specks() -> String {
    const STEPS: usize = 48;
    let mut svg = String::new();
    for (start, turned, neon) in SPECKS {
        let falls: Vec<_> = (0..=STEPS)
            .map(|step| speck(start, turned, step as f32 / STEPS as f32))
            .collect();
        let values = |show: &dyn Fn(&(Vec2, f32, f32, bool)) -> String| {
            falls.iter().map(show).collect::<Vec<_>>().join(";")
        };
        let places = values(&|(place, ..)| format!("{},{}", number(place.x), number(place.y)));
        let glows = values(&|(_, radius, ..)| number(radius * 2.2));
        let sizes = values(&|(_, radius, ..)| number(*radius));
        let opacities = values(&|(_, _, opacity, _)| number(*opacity));
        let timing = timing(start * LOOP);
        writeln!(
            svg,
            r#"<g opacity="0"><animateMotion values="{places}" {timing}/><animate attributeName="opacity" values="{opacities}" {timing}/><circle fill="{}" fill-opacity="0.18"><animate attributeName="r" values="{glows}" {timing}/></circle><circle fill="{}"><animate attributeName="r" values="{sizes}" {timing}/></circle></g>"#,
            hex(neon.glow),
            hex(neon.core)
        )
        .unwrap();
    }
    svg
}

/// The title for the web page, moving as in the game.
fn logo_svg() -> String {
    let [left, top, width, height] = VIEW;
    let mut svg = String::new();
    writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}" fill="none" stroke-linejoin="miter">"#,
        number(left),
        number(top),
        number(width),
        number(height)
    )
    .unwrap();
    writeln!(
        svg,
        "<!-- Made by client/src/logo/tests.rs. Change it there. -->"
    )
    .unwrap();
    writeln!(svg, "<defs>{}{}</defs>", half(false), half(true)).unwrap();
    let specks = falling_specks();
    let streaks = moving_streaks();
    writeln!(svg, r#"<g clip-path="url(#back)">"#).unwrap();
    svg += &specks;
    writeln!(svg, "{}", lit(&rings(false))).unwrap();
    svg += &streaks;
    writeln!(svg, "</g>").unwrap();
    writeln!(svg, "{}", element(&darkness(4.7))).unwrap();
    let shimmer: Vec<_> = (0..=12)
        .map(|step| number(shimmer(step as f32 / 12.0 * LOOP)))
        .collect();
    writeln!(
        svg,
        r#"<g><animate attributeName="opacity" values="{}" {}/>"#,
        shimmer.join(";"),
        timing(0.0)
    )
    .unwrap();
    writeln!(svg, "{}\n</g>", lit(&arch(1.0))).unwrap();
    writeln!(svg, "{}", lit(&rims())).unwrap();
    writeln!(svg, "{}", element(&darkness(3.25))).unwrap();
    writeln!(svg, r#"<g clip-path="url(#front)">"#).unwrap();
    writeln!(svg, "{}", lit(&rings(true))).unwrap();
    svg += &streaks;
    svg += &specks;
    writeln!(svg, "</g>").unwrap();
    writeln!(svg, "{}", lit(&letters())).unwrap();
    svg + "</svg>\n"
}

/// The tab's icon: the black hole alone, still.
fn icon_svg() -> String {
    let mut marks = Vec::new();
    light(&rings(false), &mut marks);
    light(&streaks(0.0, false), &mut marks);
    marks.push(darkness(4.7));
    light(&arch(1.0), &mut marks);
    light(&rims(), &mut marks);
    marks.push(darkness(3.25));
    light(&rings(true), &mut marks);
    light(&streaks(0.0, true), &mut marks);
    let side = 21.0;
    let corner = CENTER - side / 2.0;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {side} {side}\" fill=\"none\" stroke-linejoin=\"miter\">\n<!-- Made by client/src/logo/tests.rs. Change it there. -->\n{}\n</svg>\n",
        number(corner.x),
        number(corner.y),
        elements(&marks)
    )
}

/// Whether two texts are the same, but for numbers off by a rounding in the last digit.
/// Another computer's sine can differ in its last bit, and so flip a rounded digit.
fn same_but_rounding(a: &str, b: &str) -> bool {
    fn pieces(text: &str) -> Vec<&str> {
        let numeric = |c: char| c.is_ascii_digit() || c == '.' || c == '-';
        let mut pieces = Vec::new();
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let end = rest
                .find(|c: char| numeric(c) != numeric(first))
                .unwrap_or(rest.len());
            pieces.push(&rest[..end]);
            rest = &rest[end..];
        }
        pieces
    }
    let (a, b) = (pieces(a), pieces(b));
    a.len() == b.len()
        && a.iter().zip(&b).all(|(a, b)| {
            a == b
                || matches!((a.parse::<f32>(), b.parse::<f32>()), (Ok(x), Ok(y)) if (x - y).abs() < 0.015)
        })
}

#[test]
fn rounding_is_forgiven_and_nothing_else() {
    assert!(same_but_rounding(
        r#"<path d="M1.25,-3.5"/>"#,
        r#"<path d="M1.26,-3.5"/>"#
    ));
    assert!(!same_but_rounding(
        r#"<path d="M1.25,-3.5"/>"#,
        r#"<path d="M1.35,-3.5"/>"#
    ));
    assert!(!same_but_rounding(
        r#"<path d="M1.25"/>"#,
        r#"<circle d="M1.25"/>"#
    ));
    assert!(!same_but_rounding("1.25", "1.25 2"));
}

#[test]
fn the_web_page_has_the_newest_logo() {
    for (file, made) in [("web/logo.svg", logo_svg()), ("web/icon.svg", icon_svg())] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
        if std::env::var_os("ORBIFRAG_WRITE_LOGO").is_some() {
            std::fs::write(&path, &made).unwrap();
            continue;
        }
        let kept = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            same_but_rounding(&kept, &made),
            "{file} isn't what logo.rs draws. To write it again: ORBIFRAG_WRITE_LOGO=1 cargo test -p orbifrag logo"
        );
    }
}

#[test]
fn everything_stays_in_view() {
    let [left, top, width, height] = VIEW;
    let inside = |point: Vec2, margin: f32| {
        point.x - margin >= left
            && point.y - margin >= top
            && point.x + margin <= left + width
            && point.y + margin <= top + height
    };
    for frame in 0..120 {
        let seconds = frame as f32 / 120.0 * LOOP;
        for mark in marks(seconds) {
            match &mark {
                Mark::Line { points, width, .. } => {
                    for point in points {
                        assert!(inside(*point, width / 2.0), "{mark:?} at {seconds}");
                    }
                }
                Mark::Disc { center, radius, .. } => {
                    assert!(inside(*center, *radius), "{mark:?} at {seconds}");
                }
            }
        }
    }
}

#[test]
fn it_ends_as_it_began() {
    let close = |a: &Mark, b: &Mark| match (a, b) {
        (
            Mark::Line {
                points: a,
                opacity: x,
                ..
            },
            Mark::Line {
                points: b,
                opacity: y,
                ..
            },
        ) => {
            a.len() == b.len()
                && (x - y).abs() < 1e-3
                && a.iter().zip(b).all(|(a, b)| a.distance(*b) < 1e-3)
        }
        (
            Mark::Disc {
                center: a,
                opacity: x,
                ..
            },
            Mark::Disc {
                center: b,
                opacity: y,
                ..
            },
        ) => a.distance(*b) < 1e-3 && (x - y).abs() < 1e-3,
        _ => false,
    };
    // After a loop, each streak is where the next one was.
    let (first, last) = (marks(0.0), marks(LOOP));
    assert_eq!(first.len(), last.len());
    for mark in &first {
        assert!(last.iter().any(|it| close(mark, it)), "{mark:?}");
    }
}

/// The SVG's dashes and the game's streaks are in the same places.
#[test]
fn streaks_are_where_the_dashes_start() {
    for ring in &RINGS {
        let (points, along) = ring_path(ring);
        let streaks: Vec<_> = [false, true]
            .into_iter()
            .flat_map(|front| streaks(0.0, front))
            .filter(|tube| tube.neon == ring.neon)
            .collect();
        // At the start, the first streak's middle is where the ring starts, at angle 0.
        let start = points[0];
        assert!(
            streaks
                .iter()
                .any(|tube| tube.points.iter().any(|it| it.distance(start) < 0.01)),
            "no streak at the start of the ring"
        );
        assert!((along[SAMPLES] - 1.0).abs() < 1e-5);
    }
}

/// egui draws a sliver where a line has the same point twice in a row, or a closed line
/// ends on its start.
#[test]
fn no_line_has_a_point_twice() {
    for frame in 0..120 {
        let seconds = frame as f32 / 120.0 * LOOP;
        for mark in marks(seconds) {
            if let Mark::Line { points, closed, .. } = &mark {
                let mut pairs: Vec<_> = points.windows(2).map(|it| (it[0], it[1])).collect();
                if *closed {
                    pairs.push((points[points.len() - 1], points[0]));
                }
                for (a, b) in pairs {
                    assert!(a.distance(b) > 1e-3, "{mark:?} at {seconds}");
                }
            }
        }
    }
}
