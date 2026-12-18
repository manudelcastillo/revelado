# Revelado: plan

App de escritorio para Linux y Windows. Al enchufar el móvil por USB aparece un popup pequeño con las fotos nuevas. Un clic y las copia al PC ordenadas por año y mes, sin repetir las que ya se copiaron antes.

"Revelado" es un nombre provisional. Cámbialo en `tauri.conf.json` si quieres otro.

---

## 1. Tecnología

### El problema real no es la interfaz, es el USB

Un móvil por USB no se ve como un disco. Android usa **MTP** y el iPhone usa **PTP**. Cada sistema lo resuelve distinto:

- **Windows**: la API nativa es WPD (Windows Portable Devices, COM). Sirve para Android y para iPhone (con la app Apple Devices instalada). libmtp en Windows obliga a cambiar el driver con Zadig: descartado.
- **Linux**: acceso directo al USB (usbfs) o libmtp/libgphoto2. Ojo: GNOME (gvfs) y KDE (kio) se apropian del móvil al conectarlo, y otra app no puede abrirlo hasta que lo sueltan.

Por eso el lenguaje decide poco. Lo que decide es qué librería habla MTP en los dos sistemas.

### Comparativa

| Opción | Tamaño instalador | RAM en reposo | MTP en Windows | MTP en Linux | Veredicto |
|---|---|---|---|---|---|
| **Tauri 2 + Rust + `mtp-rs`** | ~5–8 MB | ~30–50 MB | WPD nativo (incluido) | usbfs vía `nusb` (incluido) | **Elegida** |
| Electron + Node | ~90 MB | ~150 MB+ | Sin librería seria, habría que escribir un addon C++ para WPD | node-mtp abandonado | Pesada, y el USB igual exige código nativo |
| .NET + Avalonia | ~40 MB | ~80 MB | `MediaDevices` (WPD), buena | P/Invoke a libmtp a mano | Bien en Windows, floja en Linux |
| Python + Qt | ~60 MB | ~80 MB | `pywin32` + COM a mano | `libmtp` vía ctypes | Lenta de arrancar, empaquetado frágil |
| Go + Wails | ~10 MB | ~40 MB | COM con go-ole, doloroso | cgo a libmtp | Igual que Tauri pero sin librería MTP |

### Por qué Tauri 2 + `mtp-rs`

- **Una sola librería MTP/PTP para los dos sistemas.** [`mtp-rs`](https://docs.rs/crate/mtp-rs) es Rust puro: en Linux habla USB directamente con `nusb` y en Windows usa WPD por debajo sin instalar drivers. Un solo camino de código.
- **Detección de conexión incluida.** `nusb::watch_devices` emite eventos de conexión y desconexión en Linux y Windows. No hace falta sondear.
- **Ligera.** Tauri usa el WebView del sistema (WebView2 en Windows 10/11, WebKitGTK en Linux). Arranca rápido y puede vivir en segundo plano sin pesar.
- **Plugins oficiales para todo lo de alrededor**: `autostart` (arrancar con el sistema), `single-instance`, `dialog` (elegir carpeta), `opener` (abrir carpeta), icono de bandeja.
- **Interfaz en HTML/CSS**, así el diseño de [design/popup.html](design/popup.html) se traslada casi tal cual.

**Plan B** si `mtp-rs` falla en la fase 2 con móviles reales: [`winmtp`](https://docs.rs/winmtp) en Windows y [`gphoto2`](https://docs.rs/gphoto2) (libgphoto2) en Linux, detrás del mismo módulo `device.rs`. Solo cambia ese archivo.

Riesgo conocido: `mtp-rs` es pre-1.0 y cambia rápido. Fijar versión exacta en `Cargo.toml` (`mtp-rs = "=0.37.1"` o la que funcione en la fase 2).

---

## 2. Alcance de la v1

**Hace**

1. Se queda en segundo plano (icono en la bandeja) y arranca con el sistema.
2. Al conectar un móvil en modo transferencia de archivos, abre el popup con el número de fotos y vídeos nuevos, las fechas que abarcan y el tamaño.
3. Al pulsar Copiar, copia todo lo nuevo de `DCIM/` (recursivo) a `<destino>/AAAA/AAAA-MM/`.
4. Al pulsar Mover, hace lo mismo y además borra del móvil cada archivo cuya copia se ha comprobado. También borra los que ya se copiaron en otras ocasiones y siguen en el móvil, si su copia sigue en el PC. Sirve para vaciar la memoria del móvil de una vez. Pide confirmación dentro del propio popup, sin diálogo aparte.
5. Recuerda lo copiado por teléfono: la próxima vez solo ofrece lo nuevo, aunque hayas movido o borrado las fotos del PC.
6. Si el móvil está bloqueado, lo dice y sigue sola cuando se desbloquea.
7. Ajustes: carpeta de destino y "Iniciar con el sistema". Nada más.

**No hace (a propósito, se puede añadir después)**

- Escribir en el teléfono. Lo único que hace en él es borrar, y solo con Mover.
- Vaciar el móvil cuando no hay nada nuevo (el popup no salta con 0 nuevas). Candidato: opción "Vaciar móvil" en el menú de la bandeja.
- Carpetas fuera de `DCIM` (capturas, WhatsApp). Siguiente candidato.
- Patrones de carpeta configurables, renombrado de archivos, detección de duplicados por contenido.
- "Copiar siempre sin preguntar".
- macOS (el demonio `ptpcamerad` secuestra el móvil; es trabajo aparte).
- Registrarse como manejador de Reproducción automática de Windows. La bandeja cubre lo mismo en los dos sistemas.

---

## 3. Reglas de copia (lo que no se puede romper)

- **Fecha**: EXIF `DateTimeOriginal` de la foto (JPEG, HEIC, DNG) con `kamadak-exif`. Si no hay EXIF (vídeos, PNG), la fecha de modificación que da MTP. Hora local.
- **Destino**: `<destino>/2026/2026-12/PXL_20261214_172204.jpg`. Destino por defecto: carpeta de Imágenes del sistema + `/Móvil` (`dirs::picture_dir()`).
- **Nombre repetido con distinto contenido**: `IMG_0001 (2).jpg`. Nunca sobrescribir.
- **Escritura atómica**: descargar a `nombre.ext.part` en la misma carpeta, comprobar que el tamaño coincide con el que dice el móvil, y solo entonces renombrar. Si se cancela o se desenchufa, se borra el `.part` y no queda nada a medias.
- **Registro de lo copiado**: `imported.json` en la carpeta de datos de la app (`app_data_dir`). Clave por teléfono (número de serie MTP) y por archivo (`ruta|tamaño`); el valor es la ruta donde quedó la copia en el PC. Se guarda tras cada archivo copiado, escribiendo a `.tmp` y renombrando.
- **Mover = copiar + borrar, archivo a archivo.** Un archivo del móvil solo se borra si en ese momento existe su copia en el PC con el mismo tamaño y está en el registro. Primero copia, luego comprueba, luego borra. Si algo falla con un archivo, se queda en el móvil y se sigue con el siguiente. Al final se dice cuántos no se borraron.
- **Ya copiados antes**: con Mover también se borran del móvil, pero solo si la ruta del registro sigue existiendo en el PC con el mismo tamaño. Si el usuario borró o movió esa copia, el archivo se queda en el móvil.
- **Cancelar a mitad de Mover**: deja el móvil y el PC coherentes; lo copiado y comprobado puede estar ya borrado, el resto sigue intacto.
- **Cancelar** deja lo ya copiado y registrado. Volver a conectar continúa por donde iba.
- **Espacio en disco**: comprobar antes de empezar (`fs2::available_space`). Si no cabe, decirlo en el popup y no empezar.

---

## 4. Arquitectura

```
revelado/
├─ CLAUDE.md                  reglas para el agente (sección 8)
├─ design/popup.html          referencia visual, no se compila
├─ ui/                        frontend sin framework ni bundler
│  ├─ index.html              los 4 estados del popup + ajustes
│  ├─ style.css               tokens y estilos copiados de design/popup.html
│  └─ app.js                  escucha eventos de Rust y pinta el estado
└─ src-tauri/
   ├─ tauri.conf.json         frontendDist: "../ui"
   ├─ capabilities/default.json
   └─ src/
      ├─ main.rs              bandeja, ventana popup, comandos Tauri, subcomandos CLI
      ├─ watch.rs             nusb::watch_devices → intenta abrir MTP → evento
      ├─ device.rs            todo lo que toca mtp-rs: listar, miniaturas, descargar
      └─ import.rs            lógica pura: fecha → ruta, colisiones, registro, .part
```

Cuatro archivos Rust. `import.rs` no sabe nada de USB y se prueba con tests normales. `device.rs` es el único que conoce `mtp-rs`, así el plan B solo cambia ese archivo.

**Sin framework de frontend.** Son cuatro estados y un formulario de dos campos. HTML + un `app.js` de ~150 líneas. Tauri sirve `ui/` directamente, sin Vite ni npm en el build.

**Teléfono falso para desarrollo**: si existe la variable `REVELADO_FAKE_PHONE=/ruta/carpeta`, `device.rs` trata esa carpeta como un móvil conectado. Permite desarrollar la interfaz y probar de punta a punta sin cable. El agente no puede enchufar un móvil, así que esto es lo que le deja verificar su trabajo.

### Flujo

```
USB conectado (nusb)
  └─ watch.rs: reintenta abrir MTP/PTP cada 1 s durante 60 s
       ├─ sin almacenamiento visible → evento "locked"   (estado 4)
       └─ almacenamiento visible     → device.rs lista DCIM
            └─ import.rs filtra contra imported.json
                 ├─ 0 nuevos → no molesta (solo aviso en la bandeja)
                 └─ N nuevos → muestra popup, evento "found" (estado 1)
Copiar → device.rs descarga uno a uno → evento "progress" (estado 2) → "done" (estado 3)
Mover  → confirmación en el popup (1b) → igual que Copiar, + borrar cada archivo comprobado
         → borrar los ya copiados que siguen en el PC → "done" con GB liberados
USB desconectado → si estaba copiando: error claro; si no: cierra el popup
```

### Ventana popup

`WebviewWindow` sin decoraciones, `always_on_top`, `skip_taskbar`, 360 px de ancho, alto según contenido. Se crea oculta al arrancar y se muestra/oculta, para que aparezca al instante.

- Windows: esquina inferior derecha del área de trabajo del monitor principal, 12 px de margen.
- Linux X11: esquina superior derecha.
- Linux Wayland: el compositor no deja posicionar ventanas, aparece donde decida (normalmente centrada). Aceptado.

---

## 5. Diseño

Referencia visual: [design/popup.html](design/popup.html). Ábrela en el navegador. Es la especificación: los tokens, tamaños y textos salen de ahí.

### Dirección

- **Producto.** Pasa las fotos nuevas del móvil al ordenador, ordenadas por mes, al enchufar el cable.
- **Carácter.** Tranquila, segura, un poco cálida. Aparece, dice lo justo y se va.
- **Mundo.** El laboratorio de revelado y la hoja de contactos: tiras de negativos, sobres de fotos con la fecha escrita.
- **Momento.** La tira con las 4 últimas fotos reales del móvil. Es lo único con color de la ventana; el resto es gris grafito.
- **Firma.** La fecha impresa en ámbar de las cámaras de carrete (`'26 12 18`). Aparece en la esquina de la última miniatura y junto a cada carpeta en el resumen final. En ningún otro sitio.

### Tokens

| Token | Oscuro | Claro | Uso |
|---|---|---|---|
| `--bg` | `#1c1c1e` | `#fafafa` | Fondo de la ventana |
| `--raised` | `#262628` | `#f0f0f2` | Fila de destino, fondo de la barra |
| `--line` | texto al 8 % | texto al 8 % | Bordes |
| `--text` / `--text-2` / `--text-3` | `#ececf0` / `#a6a6ae` / `#707078` | `#1c1c1e` / `#5c5c64` / `#8a8a92` | Tres roles de texto |
| `--amber` | `#e8a33d` | `#a8650a` | Firma de fecha, barra de progreso, anillo de foco. Nada más |
| `--btn` | `#ececf0` | `#1c1c1e` | Botón principal (blanco roto en oscuro, no ámbar) |

- Tema según el sistema (`prefers-color-scheme`).
- Letra del sistema (Segoe UI Variable en Windows, Cantarell/Ubuntu en Linux), para que parezca parte del escritorio. Monoespaciada (JetBrains Mono, incluida en `ui/`, sin red) solo para rutas, cifras pequeñas y la firma.
- Pesos 400 y 500. Tamaños 12, 13, 15 y 28. Cifras con `tabular-nums`.
- Rejilla de 4 px. Ventana con padding 16, radio 16. Controles radio 8, altura 32.
- Iconos lucide en línea, 16 px, trazo 1,5, color del texto secundario.
- Movimiento: la ventana entra con opacidad y 4 px de subida en 160 ms. Botones solo cambian color. Nada en bucle.

### Estados

1. **Al conectar**: nombre del móvil, tira de miniaturas, `214 fotos y vídeos nuevos`, `Del 2 al 18 de diciembre · 3,1 GB`, carpeta destino con `Cambiar`. Botones: `Ahora no` (texto discreto a la izquierda), `Mover` (secundario) y `Copiar` (principal). Copiar sigue siendo el principal porque no borra nada; `Enter` copia, nunca mueve.
1b. **Al pulsar Mover**: el mismo popup cambia a la confirmación. Cifra grande con los GB que se liberarán, una frase con cuántos archivos se borran (nuevos + ya copiados), la garantía `Solo se borra cada archivo tras comprobar su copia`, botones `Volver` y `Sí, mover`. Sin diálogo modal aparte.
2. **Copiando / Moviendo**: `132 de 214`, GB y tiempo restante, barra ámbar, miniatura y nombre del archivo actual con su carpeta destino, botón `Cancelar`.
3. **Terminado**: `214 copiados` o `214 movidos` + `18,4 GB libres en el móvil`, `Ya puedes desconectar el teléfono`, una fila por carpeta tocada con su recuento, botones `Cerrar` y `Abrir carpeta`. Si algún archivo no se pudo borrar: `3 se quedaron en el móvil` en texto secundario.
4. **Bloqueado**: `Desbloquea el teléfono`, la pista de "Transferencia de archivos", sigue sola al desbloquear.
5. **Errores** (mismo formato que el 4, título + una frase + un botón): sin espacio en disco, desconectado a mitad, otra app está usando el teléfono (ver riesgos).

Texto: frases cortas, sin exclamaciones, sin punto final en títulos y botones, números con formato español (`3,1 GB`).

Si las miniaturas fallan o tardan más de 1 s, el estado 1 se muestra sin la tira. La cifra es lo principal.

---

## 6. Fases para el agente

Cada fase termina con algo que se puede comprobar. El agente no pasa a la siguiente sin cumplir el criterio. Copia el bloque "Prompt" de cada fase tal cual en una sesión nueva de Claude Code dentro del repo.

### Fase 0 · Esqueleto (≈1 h)

**Tareas**
- `cargo install tauri-cli --version "^2"` y crear el proyecto con frontend vanilla en `ui/`.
- Plugins: `single-instance`, `autostart`, `dialog`, `opener`. Icono en la bandeja con menú `Ajustes` y `Salir`.
- Ventana popup oculta al arrancar con la configuración de la sección 4.
- Copiar `CLAUDE.md` (sección 8) a la raíz.
- Dependencias Linux para compilar: `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev`.

**Hecho cuando** `cargo tauri dev` arranca, el icono aparece en la bandeja, `Salir` cierra y una segunda instancia no abre otra.

> **Prompt**: Lee PLAN.md y CLAUDE.md. Haz la fase 0. No añadas nada que no esté en la lista. Al terminar, ejecuta `cargo tauri dev` y dime qué ves.

### Fase 1 · Lógica de copia, con tests (≈2 h)

**Tareas** (`src-tauri/src/import.rs`, sin dependencias de USB)
- `dest_path(root, date, filename, exists) -> PathBuf` con `AAAA/AAAA-MM` y sufijo ` (2)` en colisión.
- `photo_date(bytes, fallback) -> NaiveDateTime` leyendo EXIF con `kamadak-exif`.
- `Manifest` con `load`, `get(serial, key) -> Option<PathBuf>`, `add_and_save(serial, key, dest)`, guardado atómico.
- `safe_to_delete(manifest, serial, key, size) -> bool`: true solo si está en el registro y la copia existe en el PC con ese tamaño.
- `write_atomic(dest, reader, expected_size)` con `.part`, comprobación de tamaño y renombrado.

**Tests** (`cargo test`): ruta por fecha, colisión doble (`(2)`, `(3)`), EXIF presente y ausente (meter dos JPEG pequeños en `tests/fixtures/`), registro que sobrevive a recargar, `.part` que desaparece si el tamaño no coincide, `safe_to_delete` falso si la copia se borró del PC, si cambió de tamaño o si no está en el registro.

**Hecho cuando** `cargo test` pasa.

> **Prompt**: Lee PLAN.md sección 3 y haz la fase 1 con TDD: primero los tests, después el código. Nada de USB en este archivo.

### Fase 2 · Prueba con móviles reales, decisión de librería (≈2 h + tú con el cable)

Es la fase que puede cambiar el plan. Va antes de la interfaz a propósito.

**Tareas** (`device.rs` + subcomandos en `main.rs`)
- `revelado --list`: lista móviles con nombre, serie, almacenamientos y número de archivos en `DCIM`.
- `revelado --import <carpeta>`: copia lo nuevo usando `import.rs`, mostrando progreso en consola.
- `revelado --import <carpeta> --move`: además borra del móvil lo que `safe_to_delete` permita.
- `REVELADO_FAKE_PHONE` funcionando con los dos subcomandos.
- Miniatura de un archivo (`GetThumb` de PTP) si `mtp-rs` lo expone. Si no, anotarlo y seguir.

**Prueba manual (tú)**, en Linux y en Windows:
1. Android desbloqueado en "Transferencia de archivos": `--list` y `--import`.
2. El mismo móvil bloqueado: `--list` debe mostrar 0 almacenamientos, no fallar.
3. En Linux con GNOME/KDE: anotar si el escritorio ya tenía el móvil montado y si `mtp-rs` puede abrirlo igualmente.
4. iPhone (si hay): en Windows con Apple Devices instalada, y en Linux.
5. Repetir `--import`: debe copiar 0.
6. `--move` con 3–4 fotos de prueba hechas para la ocasión (no con la galería de verdad): deben desaparecer de la galería del móvil y estar en el PC. Probarlo en Android y, si hay, en iPhone (que puede no permitir borrar por PTP).

**Hecho cuando** la tabla de resultados está en `docs/fase2.md`. Si Android falla en algún sistema, aplicar el plan B de la sección 1 en `device.rs` y repetir.

> **Prompt**: Lee PLAN.md y haz la fase 2. Implementa `device.rs` con `mtp-rs` (versión exacta) y los dos subcomandos. Pruébalo con `REVELADO_FAKE_PHONE`. Luego dame los comandos exactos para que yo pruebe con el móvil y una plantilla de `docs/fase2.md` para rellenar.

### Fase 3 · Detección y flujo (≈3 h)

**Tareas**
- `watch.rs`: `nusb::watch_devices` en un hilo. Al conectar, reintentar abrir MTP/PTP cada 1 s durante 60 s. Emitir `locked`, `found`, `progress`, `done`, `error`, `gone` a la ventana.
- Comandos Tauri: `start_copy`, `start_move`, `cancel_copy`, `dismiss`, `choose_folder`, `open_folder`, `get_settings`, `set_settings`.
- Copia en un hilo aparte con cancelación (`AtomicBool`).
- Con 0 fotos nuevas no se abre el popup.
- Con el teléfono falso, simular conexión con un comando de depuración (`revelado --fake-connect`) o al arrancar si la variable existe.

**Hecho cuando** con `REVELADO_FAKE_PHONE` se ve el ciclo completo en consola (eventos en orden) y un test de integración copia la carpeta falsa entera y una segunda ejecución copia 0. Otro test mueve: la carpeta falsa queda vacía salvo un archivo cuya copia se borró del PC a propósito antes de mover.

> **Prompt**: Lee PLAN.md y haz la fase 3. La interfaz todavía puede ser texto plano que imprima los eventos. Añade el test de integración con el teléfono falso.

### Fase 4 · Interfaz (≈3 h)

**Tareas**
- Pasar `design/popup.html` a `ui/`: todos los estados (incluida la confirmación 1b) en un solo `index.html`, uno visible a la vez según el último evento.
- Ajustes en la misma ventana: carpeta destino (`Cambiar`) e "Iniciar con el sistema". Se abre desde la bandeja.
- Formato de números y fechas con `Intl` en `es-ES`.
- Teclado: `Enter` = acción principal (en el estado 1 es Copiar, nunca Mover), `Esc` = `Ahora no`/`Volver`/`Cerrar`. Foco visible.
- JetBrains Mono incluida como archivo local.

**Hecho cuando** con el teléfono falso se recorren los estados 1 → 2 → 3, y forzando errores se ven el 4 y los de la sección 5, en tema claro y oscuro. Capturas de cada estado en `docs/capturas/`, comparadas lado a lado con `design/popup.html`.

> **Prompt**: Lee PLAN.md sección 5 y `design/popup.html`. Haz la fase 4 copiando tokens, tamaños y textos del diseño sin inventar estilos nuevos. Saca capturas de cada estado en claro y oscuro y compáralas con el diseño.

### Fase 5 · Empaquetado y CI (≈2 h)

**Tareas**
- GitHub Actions con `tauri-apps/tauri-action`, matriz `windows-latest` y `ubuntu-22.04`. `cargo test` antes de empaquetar.
- Windows: instalador NSIS (`.exe`) y `.msi`.
- Linux: `.deb` y `.AppImage`. El `.deb` declara dependencia de `libmtp-common` (trae las reglas udev que dan permiso de USB al usuario conectado).
- Versión en un solo sitio (`tauri.conf.json`).

**Hecho cuando** una etiqueta `v0.1.0` genera los cuatro instaladores como artefactos de la release.

> **Prompt**: Lee PLAN.md y haz la fase 5. No firmes nada todavía; deja anotado lo que haría falta.

### Fase 6 · Prueba final (tú, ≈1 h)

En un Windows 11 y un Ubuntu limpios, con el instalador de la release:

- [ ] Instala, arranca con el sistema tras reiniciar, icono en la bandeja
- [ ] Enchufar Android bloqueado → estado 4 → desbloquear → estado 1 sin tocar nada
- [ ] Copiar 200+ fotos, mirar que las carpetas y fechas cuadran con la galería del móvil
- [ ] Desenchufar a mitad → error claro, sin archivos `.part` en el destino
- [ ] Volver a enchufar → solo ofrece las que faltaban
- [ ] Hacer 3 fotos nuevas, enchufar → ofrece 3
- [ ] Mover → las fotos desaparecen de la galería del móvil, están en el PC y abren bien; los GB liberados cuadran con el almacenamiento del móvil
- [ ] Borrar del PC una foto ya copiada, hacer Mover → esa foto sigue en el móvil
- [ ] Desenchufar a mitad de Mover → todo lo que falta en el móvil está en el PC
- [ ] Cambiar destino en Ajustes → la siguiente copia va ahí
- [ ] Destino en un disco casi lleno → aviso antes de empezar
- [ ] Tema claro y oscuro del sistema

---

## 7. Riesgos y cómo se cubren

| Riesgo | Cómo se cubre |
|---|---|
| `mtp-rs` no funciona con algún móvil | Fase 2 va antes de la UI; plan B en `device.rs` |
| En Linux, GNOME/KDE tienen el móvil abierto y no se puede reclamar | Detectarlo en la fase 2. Si pasa, mostrar "Otra aplicación está usando el teléfono" con botón que ejecuta `gio mount -u` sobre su montaje (lo mismo que hace Shotwell) |
| En Linux sin reglas udev, el usuario no tiene permiso sobre el USB | Dependencia de `libmtp-common` en el `.deb`; para AppImage, mensaje con la orden a ejecutar |
| WPD en Windows se queda colgado minutos tras cambios en el móvil (avisado en la doc de `mtp-rs`) | Timeout por operación y mensaje "El teléfono no responde, desconéctalo y vuelve a conectarlo" |
| Android arranca en "Solo carga" y no aparece como MTP | El estado 4 lo explica; la detección sigue reintentando 60 s |
| GNOME sin extensión AppIndicator no muestra iconos de bandeja | La app funciona igual (el popup no depende de la bandeja). Ajustes también accesibles ejecutando la app otra vez (single-instance la abre) |
| Mover borra una foto que no estaba bien copiada | Solo se borra tras comprobar que la copia existe con el mismo tamaño; tests de `safe_to_delete` en la fase 1 y prueba manual en las fases 2 y 6. Comparar tamaño no detecta archivos corruptos con el tamaño correcto; si se quiere más seguridad, comparar un hash del archivo copiado (cuesta leerlo otra vez) |
| El iPhone no deja borrar por PTP en algún sistema | Se comprueba en la fase 2. Si no deja, el botón Mover se oculta para ese teléfono |
| Windows SmartScreen avisa en apps sin firmar | Aceptado para uso personal; firmar si se distribuye |

---

## 8. CLAUDE.md para el repo

```markdown
# Revelado

App Tauri 2 (Rust) que copia fotos del móvil por MTP/PTP al conectar por USB. Plan completo en PLAN.md; diseño en design/popup.html.

## Reglas
- Cuatro archivos Rust: main.rs, watch.rs, device.rs, import.rs. No crear más sin motivo escrito en el PR.
- Solo device.rs importa mtp-rs. import.rs no toca USB y tiene tests.
- Frontend vanilla en ui/, sin framework, sin bundler, sin npm.
- Nunca escribir en el teléfono. Solo se borra con Mover, archivo a archivo, y solo si import::safe_to_delete lo permite. Cualquier otro borrado en el móvil es un bug.
- Para probar Mover sin móvil, usar siempre REVELADO_FAKE_PHONE con una copia de los fixtures, nunca una carpeta real.
- Nunca sobrescribir en el destino; siempre .part + comprobar tamaño + renombrar.
- Los estilos salen de los tokens de design/popup.html. No añadir colores, sombras ni tamaños nuevos.
- Textos en español, sin exclamaciones, sin punto final en títulos y botones.
- Para probar sin móvil: REVELADO_FAKE_PHONE=/ruta/carpeta.

## Comandos
- cargo tauri dev
- cargo test --manifest-path src-tauri/Cargo.toml
- revelado --list | --import <carpeta> [--move]
```

---

## 9. Preguntas abiertas

1. **¿iPhone es obligatorio en la v1?** El plan lo prueba en la fase 2 pero solo garantiza Android.
2. **¿Copiar también capturas y WhatsApp**, o solo `DCIM` (cámara)?
3. **Carpeta de destino por defecto**: `Imágenes/Móvil/AAAA/AAAA-MM`. ¿Otra estructura, por ejemplo una carpeta por teléfono si en casa hay varios?

Estimación total: 2–3 días de agente + ~2 h tuyas con el cable en las fases 2 y 6.
