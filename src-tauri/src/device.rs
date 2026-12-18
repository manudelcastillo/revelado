//! Todo lo que toca el teléfono. Único archivo que conoce mtp-rs: el plan B solo cambia este.
//! Solo lee. Borra archivo a archivo con Mover (tras comprobar la copia) y, solo en capturas,
//! con Borrar sin copiar. Nunca escribe en el teléfono.

use crate::import::{self, Manifest};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use mtp_rs::mtp::{ByteRange, FileDownload, MtpDevice, Storage};
use mtp_rs::{ObjectHandle, ObjectInfo};
use std::collections::hash_map::Entry as Slot;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tauri::async_runtime::block_on;

/// Un archivo del teléfono que pertenece a algún `import::GROUPS`.
pub struct Entry {
    /// Ruta en el teléfono, estable entre conexiones: `<almacenamiento>/DCIM/Camera/IMG.jpg`. Clave del registro.
    pub path: String,
    pub group: &'static import::Group,
    pub name: String,
    pub size: u64,
    /// Fecha de modificación según el teléfono, en hora local.
    pub modified: NaiveDateTime,
    loc: Loc,
}

enum Loc {
    File(PathBuf),
    Mtp(usize, ObjectHandle),
}

pub struct Phone {
    pub name: String,
    pub serial: String,
    kind: Kind,
}

enum Kind {
    Fake(PathBuf),
    // El dispositivo se guarda para mantener la sesión abierta mientras se usan sus almacenamientos
    Mtp { device: MtpDevice, storages: Vec<Storage> },
}

fn err(e: mtp_rs::Error) -> io::Error {
    if e.is_exclusive_access() {
        let hint = if cfg!(target_os = "linux") { ". Suéltalo con: gio mount -l y gio mount -u mtp://…" } else { "" };
        io::Error::new(io::ErrorKind::ResourceBusy, format!("Otra aplicación está usando el teléfono{hint}"))
    } else {
        io::Error::other(e.to_string())
    }
}

fn fake_dir() -> Option<PathBuf> {
    std::env::var_os("REVELADO_FAKE_PHONE").map(PathBuf::from)
}

impl Phone {
    /// Una carpeta que hace de teléfono, con su `DCIM/` dentro.
    pub fn fake(dir: &Path) -> io::Result<Phone> {
        let dir = fs::canonicalize(dir)?;
        Ok(Phone { name: "Teléfono falso".into(), serial: format!("fake:{}", dir.display()), kind: Kind::Fake(dir) })
    }
}

/// Todos los teléfonos conectados. Con `REVELADO_FAKE_PHONE=/carpeta`, solo esa carpeta.
/// Un teléfono que no se puede abrir aparece como `Err` sin impedir abrir los demás.
pub fn open_all() -> io::Result<Vec<io::Result<Phone>>> {
    if let Some(dir) = fake_dir() {
        return Ok(vec![Phone::fake(&dir)]);
    }
    let infos = MtpDevice::list_devices().map_err(err)?;
    Ok(infos.into_iter().map(|info| open_one(&info)).collect())
}

/// Abre el teléfono conectado en ese puerto USB (el `port` que da `watch`).
pub fn open_at(port: u64) -> io::Result<Phone> {
    if let Some(dir) = fake_dir() {
        return Phone::fake(&dir);
    }
    let infos = MtpDevice::list_devices().map_err(err)?;
    let info = infos.iter().find(|i| i.location_id == port).ok_or_else(|| io::Error::other("El teléfono se ha desconectado"))?;
    open_one(info)
}

pub enum Usb {
    Arrived(u64),
    Left(u64),
}

/// Avisa de cada teléfono que se conecta o desconecta, incluidos los que ya estaban al empezar.
/// No vuelve nunca. Con el teléfono falso, avisa una vez de que está conectado.
pub fn watch(mut on: impl FnMut(Usb)) -> io::Result<()> {
    use futures_util::StreamExt;
    if fake_dir().is_some() {
        on(Usb::Arrived(0));
        loop {
            std::thread::park();
        }
    }
    let mut events = mtp_rs::mtp::watch_devices().map_err(err)?;
    while let Some(ev) = block_on(events.next()) {
        on(match ev {
            mtp_rs::mtp::HotplugEvent::Arrived(i) => Usb::Arrived(i.location_id),
            mtp_rs::mtp::HotplugEvent::Left(i) => Usb::Left(i.location_id),
        });
    }
    Ok(())
}

fn open_one(info: &mtp_rs::mtp::MtpDeviceInfo) -> io::Result<Phone> {
    let device = block_on(MtpDevice::open_by_location(info.location_id)).map_err(err)?;
    // Bloqueado: abre bien pero no enseña almacenamientos
    let storages = block_on(device.storages()).map_err(err)?;
    let d = device.device_info();
    let serial = [d.serial_number.as_str(), info.serial_number.as_deref().unwrap_or("")]
        .into_iter()
        .find(|s| !s.is_empty())
        .map(str::to_owned)
        // shortcut: sin número de serie, dos teléfonos del mismo modelo comparten registro; no se ha visto en móviles reales
        .unwrap_or_else(|| format!("{} {}", d.manufacturer, d.model));
    Ok(Phone {
        name: format!("{} {}", d.manufacturer, d.model).trim().to_owned(),
        serial,
        kind: Kind::Mtp { storages, device },
    })
}

/// Linux: GNOME (gvfs) abre el teléfono al conectarlo y no deja que nadie más lo abra.
/// Desmontarlo solo hace que lo suelte; no toca nada del teléfono.
pub fn release_from_desktop() -> io::Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    // shortcut: solo gvfs (GNOME y derivados); KDE usa kiod, añadirlo si aparece en la prueba
    let out = std::process::Command::new("gio").args(["mount", "-l"]).output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut uris: Vec<&str> =
        text.split_whitespace().filter(|w| w.starts_with("mtp://") || w.starts_with("gphoto2://")).collect();
    uris.sort();
    uris.dedup();
    for uri in uris {
        std::process::Command::new("gio").args(["mount", "-u", uri]).status()?;
    }
    Ok(())
}

fn local_from_mtp(d: &mtp_rs::DateTime) -> Option<NaiveDateTime> {
    match d.offset {
        // Sin zona (lo normal): ya es la hora local del teléfono
        None => NaiveDate::from_ymd_opt(d.year.into(), d.month.into(), d.day.into())?
            .and_hms_opt(d.hour.into(), d.minute.into(), d.second.into()),
        Some(_) => Some(DateTime::from_timestamp(d.to_unix_seconds()?, 0)?.with_timezone(&Local).naive_local()),
    }
}

fn walk_fake(dir: &Path, rel: &str, seen: &mut HashSet<String>, out: &mut Vec<Entry>) -> io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        let path = format!("{rel}/{name}");
        let meta = item.metadata()?;
        if meta.is_dir() {
            walk_fake(&item.path(), &path, seen, out)?;
        } else if let Some(group) = import::group_of(&path).filter(|_| seen.insert(path.clone())) {
            let modified = DateTime::<Local>::from(meta.modified()?).naive_local();
            out.push(Entry { path, group, name, size: meta.len(), modified, loc: Loc::File(item.path()) });
        }
    }
    Ok(())
}

/// Busca una carpeta por su ruta (`Android/media/…`) bajando nivel a nivel, sin distinguir mayúsculas.
/// Devuelve la carpeta y su ruta con los nombres reales. Guarda cada listado para no repetirlo.
fn find_folder(
    s: &Storage,
    path: &str,
    cache: &mut HashMap<Option<ObjectHandle>, Vec<ObjectInfo>>,
) -> io::Result<Option<(ObjectInfo, String)>> {
    let mut parent = None;
    let mut found: Option<ObjectInfo> = None;
    let mut real = Vec::new();
    for part in path.split('/') {
        let listing = match cache.entry(parent) {
            Slot::Occupied(o) => o.into_mut(),
            Slot::Vacant(v) => v.insert(block_on(s.list_objects(parent)).map_err(err)?),
        };
        let Some(o) = listing.iter().find(|o| o.is_folder() && o.filename.eq_ignore_ascii_case(part)) else {
            return Ok(None);
        };
        real.push(o.filename.clone());
        parent = Some(o.handle);
        found = Some(o.clone());
    }
    Ok(found.map(|f| (f, real.join("/"))))
}

impl Phone {
    /// Espacio libre en el teléfono, leído ahora. `None` en el teléfono falso.
    pub fn free_bytes(&self) -> Option<u64> {
        match &self.kind {
            Kind::Fake(_) => None,
            Kind::Mtp { device, .. } => Some(block_on(device.storages()).ok()?.iter().map(|s| s.info().free_space).sum()),
        }
    }

    /// Descripción de cada almacenamiento visible. Vacío si el teléfono está bloqueado.
    pub fn storages(&self) -> Vec<String> {
        match &self.kind {
            Kind::Fake(dir) => vec![format!("Carpeta {}", dir.display())],
            Kind::Mtp { storages, .. } => storages
                .iter()
                .map(|s| {
                    let i = s.info();
                    format!(
                        "{}: {:.1} GB libres de {:.1} GB",
                        i.description,
                        i.free_space as f64 / 1e9,
                        i.total_capacity as f64 / 1e9
                    )
                })
                .collect(),
        }
    }

    /// Todos los archivos de las carpetas de `import::GROUPS`, recursivo, sin repetir los que caen en dos.
    pub fn list(&self) -> io::Result<Vec<Entry>> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        match &self.kind {
            Kind::Fake(dir) => {
                for folder in import::all_folders() {
                    if dir.join(folder).is_dir() {
                        walk_fake(&dir.join(folder), folder, &mut seen, &mut out)?;
                    }
                }
            }
            Kind::Mtp { storages, .. } => {
                for (si, s) in storages.iter().enumerate() {
                    let mut cache = HashMap::new();
                    for folder in import::all_folders() {
                        let Some((top, top_path)) = find_folder(s, folder, &mut cache)? else { continue };
                        let objects = block_on(s.list_objects_recursive(Some(top.handle))).map_err(err)?;
                        let names: HashMap<_, _> = objects.iter().map(|o| (o.handle, (o.parent, o.filename.as_str()))).collect();
                        for o in objects.iter().filter(|o| !o.is_folder()) {
                            // Ruta relativa al almacenamiento, subiendo por los padres hasta la carpeta del grupo
                            let mut parts = vec![o.filename.as_str()];
                            let mut parent = o.parent;
                            while let Some((up, name)) = names.get(&parent) {
                                parts.push(name);
                                parent = *up;
                            }
                            parts.push(&top_path);
                            parts.reverse();
                            let rel = parts.join("/");
                            let Some(group) = import::group_of(&rel) else { continue };
                            let path = format!("{}/{rel}", s.info().description);
                            if !seen.insert(path.clone()) {
                                continue;
                            }
                            let modified = o.modified.as_ref().or(o.created.as_ref()).and_then(local_from_mtp);
                            out.push(Entry {
                                path,
                                group,
                                name: o.filename.clone(),
                                size: o.size,
                                // shortcut: sin fecha del teléfono va al mes actual; las fotos suelen traer EXIF
                                modified: modified.unwrap_or_else(|| Local::now().naive_local()),
                                loc: Loc::Mtp(si, o.handle),
                            });
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// Lector del contenido del archivo, en trozos.
    pub fn open(&self, e: &Entry) -> io::Result<Box<dyn Read + '_>> {
        match (&self.kind, &e.loc) {
            (Kind::Fake(_), Loc::File(p)) => Ok(Box::new(File::open(p)?)),
            (Kind::Mtp { storages, .. }, Loc::Mtp(si, h)) => {
                let dl = block_on(storages[*si].download(*h, ByteRange::Full)).map_err(err)?;
                Ok(Box::new(DownloadReader { dl, buf: Vec::new(), pos: 0 }))
            }
            _ => unreachable!("Entry de otro teléfono"),
        }
    }

    /// Miniatura PTP (`GetThumb`).
    pub fn thumbnail(&self, e: &Entry) -> io::Result<Vec<u8>> {
        match (&self.kind, &e.loc) {
            (Kind::Mtp { storages, .. }, Loc::Mtp(si, h)) => block_on(storages[*si].thumbnail(*h)).map_err(err),
            _ => Err(io::Error::new(io::ErrorKind::Unsupported, "el teléfono falso no tiene miniaturas")),
        }
    }

    /// Borra el archivo del teléfono solo si `import::safe_to_delete` lo permite. Devuelve si lo borró.
    pub fn delete_if_safe(&self, e: &Entry, manifest: &Manifest) -> io::Result<bool> {
        if !import::safe_to_delete(manifest, &self.serial, &import::key(&e.path, e.size), e.size) {
            return Ok(false);
        }
        self.remove(e)?;
        Ok(true)
    }

    /// Borrar sin copiar: solo en los grupos que lo permiten (las capturas). Se niega con cualquier otro.
    pub fn delete_without_copy(&self, e: &Entry) -> io::Result<()> {
        if !e.group.delete_without_copy {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("{} no se puede borrar sin copiar", e.path)));
        }
        self.remove(e)
    }

    /// Los dos únicos caminos que llegan aquí son los de arriba.
    fn remove(&self, e: &Entry) -> io::Result<()> {
        match (&self.kind, &e.loc) {
            (Kind::Fake(_), Loc::File(p)) => fs::remove_file(p),
            (Kind::Mtp { storages, .. }, Loc::Mtp(si, h)) => block_on(storages[*si].delete(*h)).map_err(err),
            _ => unreachable!("Entry de otro teléfono"),
        }
    }
}

/// Adapta la descarga asíncrona de mtp-rs a `Read`, para que import::write_atomic no sepa de USB.
struct DownloadReader {
    dl: FileDownload,
    buf: Vec<u8>,
    pos: usize,
}

impl Read for DownloadReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        // Un trozo vacío no es el final; solo None lo es
        while self.pos == self.buf.len() {
            match block_on(self.dl.next_chunk()) {
                None => return Ok(0),
                Some(chunk) => self.buf = chunk.map_err(err)?.to_vec(),
            }
            self.pos = 0;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}
