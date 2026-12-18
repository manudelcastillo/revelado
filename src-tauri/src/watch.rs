//! Detección y flujo: al conectar, abrir el teléfono, ver qué hay nuevo y copiar o mover en un hilo aparte.
//! No conoce Tauri: los eventos salen por `emit`, así se prueba con el teléfono falso.

use crate::device::{self, Entry, Phone, Usb};
use crate::import::{self, Manifest};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Lo que la ventana necesita para pintarse; `state` elige la pantalla.
#[derive(Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Event {
    /// `notify`: hay algo nuevo en los grupos elegidos y hay que enseñar la ventana. Si no, solo se guarda.
    Found { name: String, dest: String, thumbs: Vec<Vec<u8>>, notify: bool, groups: Vec<GroupInfo> },
    Locked { name: String },
    /// `mode`: copy, move o delete (borrar capturas sin copiar)
    Progress { mode: &'static str, done: usize, total: usize, bytes_done: u64, bytes_total: u64, file: String, folder: String },
    Done { mode: &'static str, copied: usize, deleted: usize, kept: usize, failed: usize, folders: Vec<(String, usize)>, free: Option<u64> },
    /// `kind`: busy (otra app tiene el teléfono), space (no cabe), gone (desconectado a mitad), other
    Error { kind: &'static str, message: String },
    Gone,
}

/// Resumen de un grupo en el teléfono, para la fila del popup.
#[derive(Clone, serde::Serialize)]
pub struct GroupInfo {
    id: &'static str,
    label: &'static str,
    /// Nuevas: sin copiar todavía
    count: usize,
    bytes: u64,
    first: String,
    last: String,
    /// Con Mover: las nuevas más las ya copiadas cuya copia sigue en el PC
    move_count: usize,
    move_bytes: u64,
    /// Con Borrar: todas, copiadas o no
    all_count: usize,
    all_bytes: u64,
    delete: bool,
}

#[derive(Default)]
pub struct Summary {
    pub copied: usize,
    pub deleted: usize,
    pub kept: usize,
    pub failed: usize,
    /// Carpeta de destino → archivos copiados en ella
    pub folders: BTreeMap<PathBuf, usize>,
}

/// Fotos hasta este tamaño se leen enteras para sacar el EXIF; lo mayor son vídeos, sin EXIF, y van en trozos.
const IN_MEMORY: u64 = 64 << 20;

/// Corta una descarga a mitad al cancelar. Error normal, no `Interrupted`: io::copy reintenta esos.
struct Cancellable<'a, R> {
    inner: R,
    cancel: &'a AtomicBool,
}

impl<R: Read> Read for Cancellable<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.load(Relaxed) {
            return Err(io::Error::other("Cancelado"));
        }
        self.inner.read(buf)
    }
}

fn copy_one(phone: &Phone, e: &Entry, root: &Path, manifest: &mut Manifest, cancel: &AtomicBool) -> io::Result<PathBuf> {
    let mut reader = Cancellable { inner: phone.open(e)?, cancel };
    let mut bytes = Vec::new();
    let date = if e.size <= IN_MEMORY {
        reader.read_to_end(&mut bytes)?;
        import::photo_date(&bytes, e.modified)
    } else {
        e.modified
    };
    let dest = import::dest_path(&root.join(e.group.sub), date, &e.name, |p| p.exists());
    if e.size <= IN_MEMORY {
        import::write_atomic(&dest, &bytes[..], e.size)?;
    } else {
        import::write_atomic(&dest, reader, e.size)?;
    }
    manifest.add_and_save(&phone.serial, &import::key(&e.path, e.size), &dest)?;
    Ok(dest)
}

fn is_new(manifest: &Manifest, serial: &str, e: &Entry) -> bool {
    manifest.get(serial, &import::key(&e.path, e.size)).is_none()
}

/// Copia lo nuevo de `entries` y, con `moving`, borra del teléfono cada archivo cuya copia se comprueba.
/// Un fallo con un archivo no para los demás. `progress` se llama tras cada archivo, con su destino si se copió.
pub fn copy_all(
    phone: &Phone,
    entries: &[Entry],
    root: &Path,
    manifest: &mut Manifest,
    moving: bool,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, &Entry, Option<&Path>),
) -> Summary {
    let mut s = Summary::default();
    for (i, e) in entries.iter().enumerate() {
        if cancel.load(Relaxed) {
            break;
        }
        let mut dest = None;
        if is_new(manifest, &phone.serial, e) {
            match copy_one(phone, e, root, manifest, cancel) {
                Ok(d) => {
                    s.copied += 1;
                    *s.folders.entry(d.parent().unwrap_or(root).to_path_buf()).or_default() += 1;
                    dest = Some(d);
                }
                Err(_) if cancel.load(Relaxed) => break,
                Err(err) => {
                    s.failed += 1;
                    s.kept += moving as usize;
                    eprintln!("{}: no se pudo copiar: {err}", e.path);
                    progress(i, e, None);
                    continue;
                }
            }
        }
        if moving {
            match phone.delete_if_safe(e, manifest) {
                Ok(true) => s.deleted += 1,
                Ok(false) => s.kept += 1,
                Err(err) => {
                    s.kept += 1;
                    eprintln!("{}: no se pudo borrar del teléfono: {err}", e.path);
                }
            }
        }
        progress(i, e, dest.as_deref());
    }
    s
}

/// Borra del teléfono sin copiar. `Phone::delete_without_copy` se niega fuera de las capturas.
pub fn delete_all(phone: &Phone, entries: &[Entry], cancel: &AtomicBool, mut progress: impl FnMut(usize, &Entry, Option<&Path>)) -> Summary {
    let mut s = Summary::default();
    for (i, e) in entries.iter().enumerate() {
        if cancel.load(Relaxed) {
            break;
        }
        match phone.delete_without_copy(e) {
            Ok(()) => s.deleted += 1,
            Err(err) => {
                s.kept += 1;
                eprintln!("{}: no se pudo borrar del teléfono: {err}", e.path);
            }
        }
        progress(i, e, None);
    }
    s
}

/// Ruta para enseñar: sin la carpeta personal delante, como en el diseño (`Imágenes/Móvil/2026/2026-12`).
pub fn shown(p: &Path) -> String {
    dirs::home_dir().and_then(|h| p.strip_prefix(h).ok().map(Path::to_path_buf)).unwrap_or(p.to_path_buf()).display().to_string()
}

/// Espacio libre en el disco de `root`, aunque la carpeta aún no exista.
fn free_space(root: &Path) -> Option<u64> {
    root.ancestors().find(|p| p.exists()).and_then(|p| fs2::available_space(p).ok())
}

fn size_text(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9).replace('.', ",")
}

type Pending = (u64, Phone, Vec<Entry>);

pub struct Flow {
    emit: Box<dyn Fn(&Event) + Send + Sync>,
    manifest_path: PathBuf,
    pub dest: Mutex<PathBuf>,
    /// Grupos marcados (ids de `import::GROUPS`); los que avisan al conectar y se copian
    pub groups: Mutex<Vec<String>>,
    connected: Mutex<HashSet<u64>>,
    /// Puerto → número del intento en curso; uno nuevo (reconexión, Soltar) sustituye al anterior
    probing: Mutex<HashMap<u64, u64>>,
    /// Teléfono leído y esperando a que se pulse Copiar o Mover
    pending: Mutex<Option<Pending>>,
    copying: Mutex<Option<u64>>,
    cancel: AtomicBool,
    gone: AtomicBool,
    last: Mutex<Option<Event>>,
}

impl Flow {
    pub fn new(
        manifest_path: PathBuf,
        dest: PathBuf,
        groups: Vec<String>,
        emit: impl Fn(&Event) + Send + Sync + 'static,
    ) -> Arc<Flow> {
        Arc::new(Flow {
            emit: Box::new(emit),
            manifest_path,
            dest: Mutex::new(dest),
            groups: Mutex::new(groups),
            connected: Mutex::default(),
            probing: Mutex::default(),
            pending: Mutex::default(),
            copying: Mutex::default(),
            cancel: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            last: Mutex::default(),
        })
    }

    fn send(&self, ev: Event) {
        (self.emit)(&ev);
        *self.last.lock().unwrap() = Some(ev);
    }

    /// El último evento, para la ventana que se carga después de que pasara.
    pub fn last(&self) -> Option<Event> {
        self.last.lock().unwrap().clone()
    }

    /// Empieza a vigilar el USB en un hilo.
    pub fn watch(self: &Arc<Self>) {
        let flow = self.clone();
        thread::spawn(move || {
            if let Err(e) = device::watch(|usb| flow.on_usb(usb)) {
                flow.send(Event::Error { kind: "other", message: e.to_string() });
            }
        });
    }

    fn on_usb(self: &Arc<Self>, usb: Usb) {
        match usb {
            Usb::Arrived(port) => {
                self.connected.lock().unwrap().insert(port);
                self.probe(port);
            }
            Usb::Left(port) => {
                self.connected.lock().unwrap().remove(&port);
                if *self.copying.lock().unwrap() == Some(port) {
                    self.gone.store(true, Relaxed);
                    self.cancel.store(true, Relaxed);
                } else {
                    let mut pending = self.pending.lock().unwrap();
                    if pending.as_ref().is_some_and(|p| p.0 == port) {
                        *pending = None;
                    }
                    drop(pending);
                    self.send(Event::Gone);
                }
            }
        }
    }

    /// Vuelve a intentar con los teléfonos conectados; tras soltarlo del escritorio, por ejemplo.
    pub fn retry(self: &Arc<Self>) {
        let ports: Vec<u64> = self.connected.lock().unwrap().iter().copied().collect();
        for port in ports {
            self.probe(port);
        }
    }

    /// Reintenta abrir cada 1 s durante 60 s: el teléfono puede tardar, estar bloqueado o en manos del escritorio.
    fn probe(self: &Arc<Self>, port: u64) {
        let attempt = {
            let mut probing = self.probing.lock().unwrap();
            let n = probing.get(&port).map_or(1, |n| n + 1);
            probing.insert(port, n);
            n
        };
        let current = move |flow: &Flow| flow.probing.lock().unwrap().get(&port) == Some(&attempt);
        let flow = self.clone();
        thread::spawn(move || {
            let mut shown = "";
            for _ in 0..60 {
                if !flow.connected.lock().unwrap().contains(&port) || !current(&flow) {
                    break;
                }
                match device::open_at(port) {
                    Ok(phone) if phone.storages().is_empty() => {
                        if shown != "locked" {
                            flow.send(Event::Locked { name: phone.name.clone() });
                            shown = "locked";
                        }
                    }
                    Ok(phone) => {
                        if let Err(e) = flow.scan(port, phone, true) {
                            flow.send(Event::Error { kind: "other", message: e.to_string() });
                        }
                        break;
                    }
                    Err(e) if e.kind() == io::ErrorKind::ResourceBusy => {
                        if shown != "busy" {
                            flow.send(Event::Error { kind: "busy", message: e.to_string() });
                            shown = "busy";
                        }
                    }
                    Err(_) => {} // recién conectado, aún no responde
                }
                thread::sleep(Duration::from_secs(1));
            }
            let mut probing = flow.probing.lock().unwrap();
            if probing.get(&port) == Some(&attempt) {
                probing.remove(&port);
            }
        });
    }

    /// Lee las carpetas de los grupos y deja el teléfono a la espera. Avisa (`notify`) solo si hay algo nuevo
    /// en los grupos marcados y `may_notify`; tras una copia se vuelve a leer sin avisar.
    fn scan(&self, port: u64, phone: Phone, may_notify: bool) -> io::Result<()> {
        let manifest = Manifest::load(&self.manifest_path)?;
        let mut entries = phone.list()?;
        entries.sort_by_key(|e| e.modified);
        let selected = self.groups.lock().unwrap().clone();
        let day = |e: Option<&&Entry>| e.map(|e| e.modified.format("%Y-%m-%d").to_string()).unwrap_or_default();
        let mut groups = Vec::new();
        for g in import::GROUPS {
            let all: Vec<&Entry> = entries.iter().filter(|e| e.group.id == g.id).collect();
            if all.is_empty() {
                continue;
            }
            let new: Vec<&&Entry> = all.iter().filter(|e| is_new(&manifest, &phone.serial, e)).collect();
            let old: Vec<&&Entry> = all
                .iter()
                .filter(|e| import::safe_to_delete(&manifest, &phone.serial, &import::key(&e.path, e.size), e.size))
                .collect();
            let bytes: u64 = new.iter().map(|e| e.size).sum();
            groups.push(GroupInfo {
                id: g.id,
                label: g.label,
                count: new.len(),
                bytes,
                first: day(new.first().copied()),
                last: day(new.last().copied()),
                move_count: new.len() + old.len(),
                move_bytes: bytes + old.iter().map(|e| e.size).sum::<u64>(),
                all_count: all.len(),
                all_bytes: all.iter().map(|e| e.size).sum(),
                delete: g.delete_without_copy,
            });
        }
        let picked = |e: &Entry| selected.iter().any(|id| id == e.group.id);
        let notify = may_notify && entries.iter().any(|e| picked(e) && is_new(&manifest, &phone.serial, e));
        // Las 4 fotos nuevas más recientes de lo marcado, de izquierda (antigua) a derecha (reciente)
        let mut thumbs: Vec<_> = entries
            .iter()
            .rev()
            .filter(|e| picked(e) && e.name.to_lowercase().ends_with(".jpg") && is_new(&manifest, &phone.serial, e))
            .take(4)
            .filter_map(|e| phone.thumbnail(e).ok())
            .collect();
        thumbs.reverse();
        let ev = Event::Found { name: phone.name.clone(), dest: shown(&self.dest.lock().unwrap()), thumbs, notify, groups };
        *self.pending.lock().unwrap() = Some((port, phone, entries));
        self.send(ev);
        Ok(())
    }

    /// En un hilo aparte, sobre los grupos `ids` de lo que `scan` dejó a la espera:
    /// `copy` copia lo nuevo, `move` copia y borra lo comprobado, `delete` borra sin copiar (solo capturas).
    pub fn start(self: &Arc<Self>, mode: &'static str, ids: &[String]) -> io::Result<()> {
        let (port, phone, entries) =
            self.pending.lock().unwrap().take().ok_or_else(|| io::Error::other("No hay ningún teléfono listo"))?;
        let root = self.dest.lock().unwrap().clone();
        let mut manifest = Manifest::load(&self.manifest_path)?;
        let in_ids = |e: &Entry| ids.iter().any(|id| id == e.group.id);
        let need: u64 =
            entries.iter().filter(|e| mode != "delete" && in_ids(e) && is_new(&manifest, &phone.serial, e)).map(|e| e.size).sum();
        if let Some(free) = free_space(&root).filter(|free| need > *free) {
            self.send(Event::Error {
                kind: "space",
                message: format!("Hacen falta {} y en el disco quedan {}", size_text(need), size_text(free)),
            });
            *self.pending.lock().unwrap() = Some((port, phone, entries));
            return Ok(());
        }
        let todo: Vec<Entry> = entries
            .into_iter()
            .filter(|e| {
                in_ids(e)
                    && match mode {
                        "copy" => is_new(&manifest, &phone.serial, e),
                        "move" => true,
                        _ => e.group.delete_without_copy,
                    }
            })
            .collect();
        *self.copying.lock().unwrap() = Some(port);
        self.cancel.store(false, Relaxed);
        self.gone.store(false, Relaxed);
        let flow = self.clone();
        thread::spawn(move || {
            let bytes_total = todo.iter().map(|e| e.size).sum();
            let mut bytes_done = 0;
            let mut progress = |i: usize, e: &Entry, dest: Option<&Path>| {
                bytes_done += e.size;
                let folder = dest.and_then(Path::parent).and_then(|d| d.strip_prefix(&root).ok());
                flow.send(Event::Progress {
                    mode,
                    done: i + 1,
                    total: todo.len(),
                    bytes_done,
                    bytes_total,
                    file: e.name.clone(),
                    folder: folder.map(|f| f.display().to_string()).unwrap_or_default(),
                });
            };
            let s = if mode == "delete" {
                delete_all(&phone, &todo, &flow.cancel, &mut progress)
            } else {
                copy_all(&phone, &todo, &root, &mut manifest, mode == "move", &flow.cancel, &mut progress)
            };
            *flow.copying.lock().unwrap() = None;
            if flow.gone.load(Relaxed) {
                flow.send(Event::Error {
                    kind: "gone",
                    message: format!("Lo que ya se copió está en el PC ({}). Vuelve a conectarlo para seguir", s.copied),
                });
                return;
            }
            flow.send(Event::Done {
                mode,
                copied: s.copied,
                deleted: s.deleted,
                kept: s.kept,
                failed: s.failed,
                folders: s.folders.iter().map(|(d, n)| (shown(d), *n)).collect(),
                free: if mode == "copy" { None } else { phone.free_bytes() },
            });
            // Volver a leer, sin avisar, para poder seguir con otro grupo sin desconectar
            if let Err(e) = flow.scan(port, phone, false) {
                eprintln!("no se pudo volver a leer el teléfono: {e}");
            }
        });
        Ok(())
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Relaxed);
    }

    /// "Ahora no": suelta el teléfono a la espera.
    pub fn dismiss(&self) {
        *self.pending.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/phone");
    const ALL: [&str; 5] = ["camera", "screenshots", "whatsapp", "whatsapp-docs", "other"];

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for f in fs::read_dir(from).unwrap() {
            let f = f.unwrap();
            if f.file_type().unwrap().is_dir() {
                copy_dir(&f.path(), &to.join(f.file_name()));
            } else {
                fs::copy(f.path(), to.join(f.file_name())).unwrap();
            }
        }
    }

    /// Copia de los fixtures: Mover y Borrar borran en el teléfono falso y nunca deben tocar los originales.
    fn fake_phone(dir: &Path) -> Phone {
        copy_dir(Path::new(FIXTURES), &dir.join("phone"));
        Phone::fake(&dir.join("phone")).unwrap()
    }

    fn names(phone: &Phone) -> Vec<String> {
        let mut v: Vec<_> = phone.list().unwrap().into_iter().map(|e| e.name).collect();
        v.sort();
        v
    }

    fn run(phone: &Phone, root: &Path, manifest: &mut Manifest, moving: bool) -> Summary {
        let entries = phone.list().unwrap();
        copy_all(phone, &entries, root, manifest, moving, &AtomicBool::new(false), |_, _, _| {})
    }

    #[test]
    fn lists_groups_and_skips_what_must_not_be_touched() {
        let tmp = tempfile::tempdir().unwrap();
        let phone = fake_phone(tmp.path());
        let mut groups: Vec<_> = phone.list().unwrap().into_iter().map(|e| (e.group.id, e.name)).collect();
        groups.sort();
        assert_eq!(
            groups,
            [
                ("camera", "IMG_20261214_172204.jpg".into()),
                ("camera", "Screenshot_1.jpg".into()),
                ("camera", "VID_1.mp4".into()),
                ("other", "billete.pdf".into()),
                ("screenshots", "Screenshot_20261201-101500.png".into()),
                ("whatsapp", "IMG-20261201-WA0001.jpg".into()),
                ("whatsapp-docs", "factura.pdf".into()),
            ]
        );
    }

    #[test]
    fn copies_everything_then_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let phone = fake_phone(tmp.path());
        let root = tmp.path().join("pc");
        let mut manifest = Manifest::load(&tmp.path().join("imported.json")).unwrap();

        let s = run(&phone, &root, &mut manifest, false);
        assert_eq!((s.copied, s.failed), (7, 0));
        assert!(root.join("2026/2026-12/IMG_20261214_172204.jpg").is_file(), "cámara sin subcarpeta, fecha del EXIF");
        let month = |sub: &str, name: &str| fs::read_dir(root.join(sub)).unwrap().count() == 1 && {
            let year = fs::read_dir(root.join(sub)).unwrap().next().unwrap().unwrap().path();
            fs::read_dir(&year).unwrap().any(|m| m.unwrap().path().join(name).is_file())
        };
        assert!(month("Capturas", "Screenshot_20261201-101500.png"));
        assert!(month("WhatsApp", "IMG-20261201-WA0001.jpg"));
        assert!(month("WhatsApp documentos", "factura.pdf"));
        assert!(month("Otras", "billete.pdf"));

        let mut manifest = Manifest::load(&tmp.path().join("imported.json")).unwrap();
        assert_eq!(run(&phone, &root, &mut manifest, false).copied, 0);
        assert_eq!(phone.list().unwrap().len(), 7, "copiar no borra nada del teléfono");
    }

    #[test]
    fn move_keeps_file_whose_copy_was_deleted() {
        let tmp = tempfile::tempdir().unwrap();
        let phone = fake_phone(tmp.path());
        let root = tmp.path().join("pc");
        let mut manifest = Manifest::load(&tmp.path().join("imported.json")).unwrap();
        run(&phone, &root, &mut manifest, false);
        let copy = manifest.get(&phone.serial, "DCIM/Camera/Screenshot_1.jpg|632").unwrap().to_path_buf();
        fs::remove_file(copy).unwrap();

        let s = run(&phone, &root, &mut manifest, true);
        assert_eq!((s.copied, s.deleted, s.kept), (0, 6, 1));
        assert_eq!(names(&phone), ["Screenshot_1.jpg"]);
        let backup = tmp.path().join("phone/Android/media/com.whatsapp/WhatsApp/Databases/msgstore.db.crypt14");
        assert!(backup.is_file(), "la copia de los chats no se toca nunca");
    }

    #[test]
    fn delete_without_copy_only_in_screenshots() {
        let tmp = tempfile::tempdir().unwrap();
        let phone = fake_phone(tmp.path());
        let entries = phone.list().unwrap();
        let camera = entries.iter().find(|e| e.group.id == "camera").unwrap();
        assert_eq!(phone.delete_without_copy(camera).unwrap_err().kind(), io::ErrorKind::PermissionDenied);

        // delete_all con todo: borra la captura y se niega con el resto
        let s = delete_all(&phone, &entries, &AtomicBool::new(false), |_, _, _| {});
        assert_eq!((s.deleted, s.kept), (1, 6));
        assert!(!names(&phone).contains(&"Screenshot_20261201-101500.png".to_string()));
        assert_eq!(phone.list().unwrap().len(), 6);
    }

    #[test]
    fn cancel_before_start_copies_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let phone = fake_phone(tmp.path());
        let mut manifest = Manifest::load(&tmp.path().join("imported.json")).unwrap();
        let entries = phone.list().unwrap();
        let s = copy_all(&phone, &entries, &tmp.path().join("pc"), &mut manifest, false, &AtomicBool::new(true), |_, _, _| {});
        assert_eq!(s.copied, 0);
    }

    fn flow_with(tmp: &Path, groups: &[&str]) -> (Arc<Flow>, mpsc::Receiver<serde_json::Value>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let flow = Flow::new(
            tmp.join("imported.json"),
            tmp.join("pc"),
            groups.iter().map(|g| g.to_string()).collect(),
            move |ev: &Event| tx.lock().unwrap().send(serde_json::to_value(ev).unwrap()).unwrap(),
        );
        (flow, rx)
    }

    /// Ciclo completo con eventos: conectar → found → copiar la cámara → progress ×3 → done → found (relectura sin avisar).
    #[test]
    fn flow_events_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let phone = fake_phone(tmp.path());
        let (flow, rx) = flow_with(tmp.path(), &["camera"]);
        flow.scan(7, phone, true).unwrap();
        flow.start("copy", &["camera".into()]).unwrap();
        let events: Vec<_> = (0..6).map(|_| rx.recv_timeout(Duration::from_secs(10)).unwrap()).collect();
        let states: Vec<_> = events.iter().map(|e| e["state"].as_str().unwrap()).collect();
        assert_eq!(states, ["found", "progress", "progress", "progress", "done", "found"]);
        assert_eq!(events[0]["notify"], true);
        assert_eq!(events[0]["groups"].as_array().unwrap().len(), ALL.len());
        assert_eq!(events[5]["notify"], false, "tras copiar se relee sin volver a saltar");
        let camera = &events[5]["groups"][0];
        assert_eq!((camera["id"].as_str(), camera["count"].as_u64()), (Some("camera"), Some(0)));
    }

    #[test]
    fn no_popup_when_only_unselected_groups_have_new() {
        let tmp = tempfile::tempdir().unwrap();
        let phone = fake_phone(tmp.path());
        let root = tmp.path().join("pc");
        let mut manifest = Manifest::load(&tmp.path().join("imported.json")).unwrap();
        let camera: Vec<Entry> = phone.list().unwrap().into_iter().filter(|e| e.group.id == "camera").collect();
        copy_all(&phone, &camera, &root, &mut manifest, false, &AtomicBool::new(false), |_, _, _| {});

        let (flow, rx) = flow_with(tmp.path(), &["camera"]);
        flow.scan(7, phone, true).unwrap();
        assert_eq!(rx.recv().unwrap()["notify"], false, "WhatsApp tiene nuevas pero no está marcado");
    }
}
