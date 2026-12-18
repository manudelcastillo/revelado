//! Lógica pura de copia: fecha → ruta, colisiones, registro y escritura atómica.
//! Nada de USB aquí; device.rs entrega bytes y tamaños.

use chrono::NaiveDateTime;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// `<root>/AAAA/AAAA-MM/<nombre>`, con ` (2)`, ` (3)`… si ya existe.
pub fn dest_path(root: &Path, date: NaiveDateTime, filename: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let dir = root.join(date.format("%Y").to_string()).join(date.format("%Y-%m").to_string());
    let name = Path::new(filename);
    let stem = name.file_stem().unwrap_or(name.as_os_str()).to_string_lossy();
    let ext = name.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut path = dir.join(filename);
    let mut n = 2;
    while exists(&path) {
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path
}

/// EXIF `DateTimeOriginal` (hora local de la cámara) o `fallback` si no hay.
pub fn photo_date(bytes: &[u8], fallback: NaiveDateTime) -> NaiveDateTime {
    let exif = exif::Reader::new().read_from_container(&mut io::Cursor::new(bytes));
    let field = exif.as_ref().ok().and_then(|e| e.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY));
    match field.map(|f| &f.value) {
        Some(exif::Value::Ascii(v)) if !v.is_empty() => {
            NaiveDateTime::parse_from_str(&String::from_utf8_lossy(&v[0]), "%Y:%m:%d %H:%M:%S").unwrap_or(fallback)
        }
        _ => fallback,
    }
}

/// Un tipo de carpeta del teléfono que se puede copiar. `sub` es la subcarpeta en el PC
/// (vacía para la cámara, que va directa a `<destino>/AAAA/AAAA-MM`).
#[derive(Debug, PartialEq)]
pub struct Group {
    pub id: &'static str,
    pub label: &'static str,
    pub sub: &'static str,
    /// Carpetas del teléfono, relativas al almacenamiento
    pub folders: &'static [&'static str],
    /// Se puede borrar del teléfono sin copiar. Solo las capturas: decisión del usuario, ver CLAUDE.md
    pub delete_without_copy: bool,
}

pub const GROUPS: &[Group] = &[
    Group { id: "camera", label: "Cámara", sub: "", folders: &["DCIM"], delete_without_copy: false },
    Group {
        id: "screenshots",
        label: "Capturas de pantalla",
        sub: "Capturas",
        folders: &["Pictures/Screenshots", "DCIM/Screenshots"],
        delete_without_copy: true,
    },
    Group {
        id: "whatsapp",
        label: "WhatsApp fotos y vídeos",
        sub: "WhatsApp",
        // La segunda forma es la de Android antiguo, en la raíz
        folders: &[
            "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Images",
            "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Video",
            "WhatsApp/Media/WhatsApp Images",
            "WhatsApp/Media/WhatsApp Video",
        ],
        delete_without_copy: false,
    },
    Group {
        id: "whatsapp-docs",
        label: "WhatsApp documentos y audios",
        sub: "WhatsApp documentos",
        folders: &[
            "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Documents",
            "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Audio",
            "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Voice Notes",
            "WhatsApp/Media/WhatsApp Documents",
            "WhatsApp/Media/WhatsApp Audio",
            "WhatsApp/Media/WhatsApp Voice Notes",
        ],
        delete_without_copy: false,
    },
    Group {
        id: "other",
        label: "Descargas y otras apps",
        sub: "Otras",
        folders: &["Download", "Pictures", "Movies"],
        delete_without_copy: false,
    },
];

/// Todas las carpetas del teléfono que hay que listar.
pub fn all_folders() -> impl Iterator<Item = &'static str> {
    GROUPS.iter().flat_map(|g| g.folders.iter().copied())
}

/// Grupo de un archivo por su ruta relativa al almacenamiento. Gana la carpeta más concreta
/// (`Pictures/Screenshots` antes que `Pictures`). Ocultos (`.nomedia`, `.thumbnails`, `.trashed-…`) nunca.
/// Lo que no está en ningún grupo (copias de WhatsApp, stickers) no se toca.
pub fn group_of(rel: &str) -> Option<&'static Group> {
    if rel.split('/').any(|part| part.starts_with('.')) {
        return None;
    }
    let lower = rel.to_lowercase();
    GROUPS
        .iter()
        .flat_map(|g| g.folders.iter().map(move |f| (g, f)))
        .filter(|(_, f)| lower.starts_with(&format!("{}/", f.to_lowercase())))
        .max_by_key(|(_, f)| f.len())
        .map(|(g, _)| g)
}

/// Clave de un archivo del móvil en el registro: `ruta|tamaño`.
pub fn key(phone_path: &str, size: u64) -> String {
    format!("{phone_path}|{size}")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

/// Registro de lo copiado: número de serie → clave → ruta de la copia en el PC.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Manifest {
    #[serde(skip)]
    path: PathBuf,
    phones: HashMap<String, HashMap<String, PathBuf>>,
}

impl Manifest {
    /// Si no existe, empieza vacío. Si está corrupto, error: perderlo haría ofrecer todo otra vez.
    pub fn load(path: &Path) -> io::Result<Self> {
        let mut m = match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Manifest::default(),
            Err(e) => return Err(e),
        };
        m.path = path.to_owned();
        Ok(m)
    }

    pub fn get(&self, serial: &str, key: &str) -> Option<&Path> {
        self.phones.get(serial)?.get(key).map(PathBuf::as_path)
    }

    pub fn add_and_save(&mut self, serial: &str, key: &str, dest: &Path) -> io::Result<()> {
        self.phones.entry(serial.to_owned()).or_default().insert(key.to_owned(), dest.to_owned());
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = with_suffix(&self.path, ".tmp");
        let mut f = File::create(&tmp)?;
        f.write_all(&serde_json::to_vec(self)?)?;
        f.sync_all()?;
        fs::rename(&tmp, &self.path)
    }
}

/// Solo se puede borrar del móvil si la copia registrada existe en el PC con el mismo tamaño.
pub fn safe_to_delete(manifest: &Manifest, serial: &str, key: &str, size: u64) -> bool {
    manifest
        .get(serial, key)
        .and_then(|p| fs::metadata(p).ok())
        .is_some_and(|m| m.is_file() && m.len() == size)
}

/// Escribe a `<dest>.part`, comprueba el tamaño y renombra. Nunca sobrescribe `dest`.
/// Si algo falla, no queda `.part`.
pub fn write_atomic(dest: &Path, mut reader: impl Read, expected_size: u64) -> io::Result<()> {
    if dest.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} ya existe", dest.display())));
    }
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = with_suffix(dest, ".part");
    let result = (|| {
        let mut f = File::create(&part)?;
        let written = io::copy(&mut reader, &mut f)?;
        if written != expected_size {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("tamaño {written}, se esperaba {expected_size}"),
            ));
        }
        f.sync_all()?;
        // shortcut: exists + rename no es atómico frente a otro proceso escribiendo el mismo nombre; basta con una sola instancia
        if dest.exists() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} ya existe", dest.display())));
        }
        fs::rename(&part, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use std::fs;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/phone/DCIM/Camera");

    fn dt(y: i32, m: u32, d: u32, h: u32, mi: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, mi, s).unwrap()
    }

    #[test]
    fn dest_path_by_year_and_month() {
        let p = dest_path(Path::new("/fotos"), dt(2026, 2, 3, 10, 0, 0), "PXL_1.jpg", |_| false);
        assert_eq!(p, Path::new("/fotos/2026/2026-02/PXL_1.jpg"));
    }

    #[test]
    fn dest_path_double_collision() {
        let taken = [PathBuf::from("/f/2026/2026-12/IMG_0001.jpg"), PathBuf::from("/f/2026/2026-12/IMG_0001 (2).jpg")];
        let p = dest_path(Path::new("/f"), dt(2026, 12, 1, 0, 0, 0), "IMG_0001.jpg", |p| taken.iter().any(|t| t == p));
        assert_eq!(p, Path::new("/f/2026/2026-12/IMG_0001 (3).jpg"));
    }

    #[test]
    fn dest_path_collision_without_extension() {
        let p = dest_path(Path::new("/f"), dt(2026, 1, 1, 0, 0, 0), "README", |p| p.ends_with("README"));
        assert_eq!(p, Path::new("/f/2026/2026-01/README (2)"));
    }

    #[test]
    fn photo_date_reads_exif() {
        let bytes = fs::read(format!("{FIXTURES}/IMG_20261214_172204.jpg")).unwrap();
        assert_eq!(photo_date(&bytes, dt(2000, 1, 1, 0, 0, 0)), dt(2026, 12, 14, 17, 22, 4));
    }

    #[test]
    fn photo_date_falls_back_without_exif() {
        let bytes = fs::read(format!("{FIXTURES}/Screenshot_1.jpg")).unwrap();
        assert_eq!(photo_date(&bytes, dt(2000, 1, 1, 0, 0, 0)), dt(2000, 1, 1, 0, 0, 0));
        assert_eq!(photo_date(b"no es una imagen", dt(2000, 1, 1, 0, 0, 0)), dt(2000, 1, 1, 0, 0, 0));
    }

    #[test]
    fn manifest_survives_reload() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sub/imported.json");
        let mut m = Manifest::load(&file).unwrap();
        assert_eq!(m.get("ABC", &key("DCIM/a.jpg", 10)), None);
        m.add_and_save("ABC", &key("DCIM/a.jpg", 10), Path::new("/pc/a.jpg")).unwrap();

        let m = Manifest::load(&file).unwrap();
        assert_eq!(m.get("ABC", "DCIM/a.jpg|10"), Some(Path::new("/pc/a.jpg")));
        assert_eq!(m.get("OTRO", "DCIM/a.jpg|10"), None);
        assert!(!file.with_extension("json.tmp").exists());
    }

    #[test]
    fn write_atomic_ok() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("2026/2026-12/a.jpg");
        write_atomic(&dest, &b"hola"[..], 4).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"hola");
        assert!(!dir.path().join("2026/2026-12/a.jpg.part").exists());
    }

    #[test]
    fn write_atomic_removes_part_on_size_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("a.jpg");
        assert!(write_atomic(&dest, &b"hol"[..], 4).is_err());
        assert!(!dest.exists());
        assert!(!dir.path().join("a.jpg.part").exists());
    }

    #[test]
    fn write_atomic_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("a.jpg");
        fs::write(&dest, b"viejo").unwrap();
        assert!(write_atomic(&dest, &b"nuevo"[..], 5).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"viejo");
    }

    #[test]
    fn safe_to_delete_cases() {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("a.jpg");
        fs::write(&copy, b"1234").unwrap();
        let mut m = Manifest::load(&dir.path().join("imported.json")).unwrap();
        m.add_and_save("S", "DCIM/a.jpg|4", &copy).unwrap();

        assert!(safe_to_delete(&m, "S", "DCIM/a.jpg|4", 4));
        assert!(!safe_to_delete(&m, "S", "DCIM/b.jpg|4", 4), "no está en el registro");
        assert!(!safe_to_delete(&m, "X", "DCIM/a.jpg|4", 4), "otro teléfono");
        fs::write(&copy, b"12345").unwrap();
        assert!(!safe_to_delete(&m, "S", "DCIM/a.jpg|4", 4), "cambió de tamaño");
        fs::remove_file(&copy).unwrap();
        assert!(!safe_to_delete(&m, "S", "DCIM/a.jpg|4", 4), "copia borrada del PC");
    }

    #[test]
    fn group_by_most_specific_folder() {
        let id = |rel| group_of(rel).map(|g| g.id);
        assert_eq!(id("DCIM/Camera/IMG_1.jpg"), Some("camera"));
        assert_eq!(id("dcim/Camera/IMG_1.jpg"), Some("camera"), "sin distinguir mayúsculas");
        assert_eq!(id("DCIM/Screenshots/s.png"), Some("screenshots"));
        assert_eq!(id("Pictures/Screenshots/s.png"), Some("screenshots"));
        assert_eq!(id("Pictures/Instagram/i.jpg"), Some("other"));
        assert_eq!(id("Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Images/Sent/w.jpg"), Some("whatsapp"));
        assert_eq!(id("WhatsApp/Media/WhatsApp Video/v.mp4"), Some("whatsapp"));
        assert_eq!(id("Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Voice Notes/202650/n.opus"), Some("whatsapp-docs"));
        assert_eq!(id("Download/factura.pdf"), Some("other"));
    }

    #[test]
    fn never_touches_hidden_backups_or_stickers() {
        assert_eq!(group_of("DCIM/.thumbnails/1.jpg"), None);
        assert_eq!(group_of("Pictures/Screenshots/.trashed-1-s.png"), None);
        assert_eq!(group_of("Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Images/.nomedia"), None);
        assert_eq!(group_of("Android/media/com.whatsapp/WhatsApp/Databases/msgstore.db.crypt14"), None);
        assert_eq!(group_of("Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Stickers/s.webp"), None);
        assert_eq!(group_of("DCIMX/a.jpg"), None, "prefijo de carpeta entera, no de texto");
    }

    #[test]
    fn only_screenshots_can_be_deleted_without_copy() {
        let deletable: Vec<_> = GROUPS.iter().filter(|g| g.delete_without_copy).map(|g| g.id).collect();
        assert_eq!(deletable, ["screenshots"]);
    }
}
