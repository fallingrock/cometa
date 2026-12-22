//! Georeferenced PNOA imagery from the simulator. The second mosaic
//! covers the surroundings, past the fine sheet.
use super::*;

const ORTHO: &[u8] = include_bytes!("../../../core/assets/demo-ortho-z19.jpg");
// Tiles in the bundled mosaic. See scripts/build-demo-ortho.py.
const M_PER_TILE: f64 = WORLD / (1 << 19) as f64;
const NW: Point = [
    256_840. * M_PER_TILE - WORLD / 2.,
    WORLD / 2. - 197_289. * M_PER_TILE,
];
const SPAN: f64 = 9. * M_PER_TILE;
const SURROUND: &[u8] = include_bytes!("../../../core/assets/demo-ortho-z17.jpg");
const WIDE_TILE: f64 = M_PER_TILE * 4.;
const WIDE_NW: Point = [
    64_208. * WIDE_TILE - WORLD / 2.,
    WORLD / 2. - 49_320. * WIDE_TILE,
];

pub(crate) fn covers([x, y]: Point) -> bool {
    (NW[0]..=NW[0] + SPAN).contains(&x) && (NW[1] - SPAN..=NW[1]).contains(&y)
}

/// The aerial photo that covers a box of the simulator's surroundings: its
/// name, its north-west corner and its side, in projected metres.
pub(crate) fn photo([x, y]: Point, wide: f64, high: f64) -> Option<(&'static str, Point, f64)> {
    let holds = |nw: Point, side: f64| {
        x - wide / 2. >= nw[0]
            && x + wide / 2. <= nw[0] + side
            && y + high / 2. <= nw[1]
            && y - high / 2. >= nw[1] - side
    };
    if holds(NW, SPAN) {
        return Some(("demo-ortho-z19.jpg", NW, SPAN));
    }
    let side = 7. * WIDE_TILE;
    holds(WIDE_NW, side).then_some(("demo-ortho-z17.jpg", WIDE_NW, side))
}

/// Both photos with their north-west corner and their side, the finest first.
pub(crate) const PHOTOS: [(&str, Point, f64, &[u8]); 2] = [
    ("demo-ortho-z19.jpg", NW, SPAN, ORTHO),
    ("demo-ortho-z17.jpg", WIDE_NW, 7. * WIDE_TILE, SURROUND),
];

/// The same photos for the page, under `world/`.
pub(crate) fn lend(name: &str) -> Option<crate::bridge::Loan> {
    let jpeg = match name {
        "demo-ortho-z19.jpg" => ORTHO,
        "demo-ortho-z17.jpg" => SURROUND,
        _ => return None,
    };
    Some(crate::bridge::Loan::Bytes("image/jpeg", jpeg.into()))
}

// The bundled scene uses a smoothed MDT05, ±600 m around the simulated
// origin. It is suitable for the example only. Never feed these interpolated
// values back into navigation, clearance checks, or plan exports.
const M_PER_DEG: f64 = 111_320.;
pub(crate) const CREDIT: &str = "PNOA · MDT05 · IGN/CNIG · CC BY 4.0 scne.es";
use cometa_core::{demo::HOME, demo_world::World};

pub(crate) fn elevation([lat, lon]: Point) -> Option<f64> {
    let east = (lon - HOME[1]) * M_PER_DEG * HOME[0].to_radians().cos();
    let north = (lat - HOME[0]) * M_PER_DEG;
    if east.abs() > 600. || north.abs() > 600. {
        return None;
    }
    let scene = World::bundled();
    let (nx, ny, cell, x, y, _) = scene.grid();
    if nx < 2
        || ny < 2
        || !(x..=x + cell * (nx - 1) as f64).contains(&east)
        || !(y..=y + cell * (ny - 1) as f64).contains(&north)
    {
        return None;
    }
    Some(scene.home_h + scene.ground_h(east, north))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_sheet_covers_the_example_inside_its_nine_by_nine_tiles() {
        assert_eq!(
            image::ImageReader::with_format(std::io::Cursor::new(ORTHO), image::ImageFormat::Jpeg)
                .into_dimensions()
                .unwrap(),
            (9 * 256, 9 * 256)
        );
        assert_eq!(
            image::ImageReader::with_format(
                std::io::Cursor::new(SURROUND),
                image::ImageFormat::Jpeg
            )
            .into_dimensions()
            .unwrap(),
            (7 * 256, 7 * 256)
        );
        assert_eq!(
            elevation(HOME),
            Some(World::bundled().home_h + World::bundled().ground_h(0., 0.))
        );
        assert_eq!(elevation([HOME[0] + 0.01, HOME[1]]), None);
        assert!(covers(atlas::project(cometa_core::demo::HOME)));
        assert!(!covers(atlas::project([41., -4.])));
        for row in include_str!("../../../../docs/examples/oaks.csv")
            .lines()
            .skip(1)
        {
            let mut cols = row.split(',').skip(1);
            let xy = std::array::from_fn(|_| cols.next().unwrap().parse().unwrap());
            assert!(covers(atlas::project(xy)));
        }
    }
}
