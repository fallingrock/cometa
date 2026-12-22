//! Recursos de la interfaz dentro del ejecutable e icono en el de Windows.
use std::fmt::Write;
use std::path::Path;

/// The updater replaces only the executable, so the page travels inside it.
/// `ui/` builds into `assets/ui`; fonts and pictures are shared with the panel.
const EMBEDDED: [(&str, &str); 3] = [
    ("assets/ui", ""),
    ("assets/fonts", "fonts/"),
    ("assets/grafito", "grafito/"),
];

fn main() {
    let root = std::env::var("CARGO_MANIFEST_DIR").expect("cargo");
    let mut table = String::from("pub(super) static EMBEDDED: &[(&str, &[u8])] = &[\n");
    for (folder, prefix) in EMBEDDED {
        println!("cargo:rerun-if-changed={folder}");
        let mut files: Vec<_> = std::fs::read_dir(Path::new(&root).join(folder))
            .expect("recursos de la interfaz: ejecuta `pnpm build` en ui/")
            .map(|entry| entry.expect("recurso").path())
            .filter(|path| {
                path.extension().is_some_and(|ext| {
                    [
                        "html", "js", "mjs", "css", "svg", "png", "jpg", "ttf", "woff2",
                    ]
                    .iter()
                    .any(|kind| ext == *kind)
                })
            })
            // Only the web panel uses Inter, and it brings its own copy.
            .filter(|path| {
                !path
                    .file_stem()
                    .is_some_and(|name| name.to_string_lossy().starts_with("Inter"))
            })
            .collect();
        files.sort();
        for path in files {
            let name = path.file_name().expect("nombre").to_string_lossy();
            writeln!(
                table,
                "    ({:?}, include_bytes!({path:?})),",
                format!("{prefix}{name}")
            )
            .expect("tabla");
        }
    }
    table.push_str("];\n");
    let out = std::env::var("OUT_DIR").expect("cargo");
    std::fs::write(Path::new(&out).join("embedded.rs"), table).expect("tabla de recursos");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.compile().expect("recursos de Windows (icono)");
    }
}
