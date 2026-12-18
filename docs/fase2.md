# Fase 2 · Resultados con móviles reales

`mtp-rs` = 0.43.1

Rellenar cada casilla con OK, FALLA (y el mensaje) o N/A.

## Equipos

| | Linux | Windows |
|---|---|---|
| Sistema y versión | | |
| Escritorio (GNOME/KDE/otro) | GNOME | — |
| Android (marca, modelo, versión) | Nothing A063 | |
| iPhone (modelo, iOS) | | |

## Android

| Prueba | Linux | Windows |
|---|---|---|
| 1. `--list` desbloqueado: nombre, serie, almacenamientos, nº de archivos en DCIM | OK: 1 almacenamiento, 267 archivos | |
| 1. `--list`: ¿sale tamaño de miniatura? | OK en JPEG (16 KB); un .mp4 da `GeneralError` | |
| 1. `--import`: copia todo, fechas y carpetas cuadran con la galería | | |
| 1. `--import`: velocidad aproximada (MB/s) o tiempo total | | |
| 2. `--list` bloqueado: 0 almacenamientos, sin fallar | | |
| 3. El escritorio ya tenía el móvil montado (sí/no) | Sí, gvfsd-mtp lo abre al conectar | — |
| 3. `mtp-rs` lo abre igualmente (si no: mensaje exacto) | No: "Otra aplicación está usando el teléfono". Tras `gio mount -u mtp://…` abre bien | — |
| 5. Repetir `--import`: copia 0 | | |
| 6. `--move` con 3–4 fotos de prueba: desaparecen de la galería y están en el PC | | |

## iPhone

| Prueba | Linux | Windows |
|---|---|---|
| `--list` | | |
| `--import` | | |
| Repetir `--import`: copia 0 | | |
| `--move`: ¿deja borrar? | | |

## Notas

- Linux/GNOME: confirmado el riesgo de la sección 7. La fase 3 necesita el botón que ejecuta `gio mount -u` sobre el montaje MTP.

## Decisión

- [ ] `mtp-rs` sirve en los dos sistemas: seguir con la fase 3
- [ ] Falla Android en algún sistema: plan B en `device.rs`
- [ ] iPhone no deja borrar: ocultar Mover para iPhone
