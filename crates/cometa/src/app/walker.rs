//! An articulated hiker in the simulator's local east/north/up coordinates.
//! The camera, terrain, light and clock are shared with the virtual scene.

use cometa_core::demo_world::World;

type Point = [f64; 3];

// One short sight line through the height map and the nearby solid trees.
// Approximate foliage with the same ellipsoid as the simulator's collision test.
fn visible(world: &World, camera: Point, chest: Point) -> bool {
    let v: Point = std::array::from_fn(|i| chest[i] - camera[i]);
    let len = v[0].hypot(v[1]);
    let at = |t: f64| -> Point { std::array::from_fn(|i| camera[i] + v[i] * t) };
    for i in 1..12 {
        let [e, n, z] = at(i as f64 / 12.);
        if z <= world.ground_h(e, n) {
            return false;
        }
    }
    let [e, n, _] = at(0.5);
    for tree in world.trees_near(e, n, len * 0.5) {
        let t =
            ((tree.e - camera[0]) * v[0] + (tree.n - camera[1]) * v[1]) / (len * len).max(0.001);
        let [x, y, z] = at(t.clamp(0., 1.));
        let r = (x - tree.e).hypot(y - tree.n);
        let (center, height) = tree.crown();
        let dz = z - tree.base - center;
        if (r < tree.trunk_r() && dz <= 0.)
            || (r / tree.crown_r).powi(2) + (dz / height).powi(2) < 1.
        {
            return false;
        }
    }
    true
}
