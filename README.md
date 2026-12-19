# Revelado

Copia las fotos del móvil al PC al conectarlo por USB, ordenadas por año y mes, sin repetir las que ya copió.
Para Windows y Linux. Android por MTP; iPhone por PTP sin garantías todavía.

- Al conectar el móvil sale un aviso con lo nuevo: cámara, capturas, WhatsApp, descargas.
- **Copiar** deja todo en el móvil. **Mover** copia, comprueba cada copia y solo entonces la borra del móvil.
- Las capturas de pantalla también se pueden **borrar** del móvil sin copiarlas, con confirmación.
- Nunca toca las copias de seguridad de WhatsApp ni nada fuera de las carpetas de fotos y documentos.

## Instalar

Descarga el instalador de tu sistema en [Releases](https://github.com/manudelcastillo/revelado/releases):

| Sistema | Archivo |
|---|---|
| Windows 10/11 | `Revelado_<versión>_x64-setup.exe` |
| Debian, Ubuntu | `Revelado_<versión>_amd64.deb` |
| Cualquier Linux | `Revelado_<versión>_amd64.AppImage` |

En Windows se instala en `C:\Program Files\Revelado` y pide permiso de administrador.

Los instaladores no están firmados: Windows avisará con SmartScreen ("Más información" → "Ejecutar de todas formas").

En Linux con GNOME, el escritorio abre el móvil al conectarlo; la app ofrece un botón **Soltar** para recuperarlo.

## Actualizar

**Windows desde la 0.1.0-beta** — A partir de la 0.3.0 puedes instalar directamente la nueva versión. Espera a que acaben las transferencias y elige **Salir** en la bandeja. El instalador redirige los accesos del menú Inicio y del escritorio y el inicio automático del usuario que todavía apunten a la beta original. La beta queda instalada en su carpeta de usuario. Si la desinstalas después, revisa **Iniciar con el sistema** en Ajustes porque el desinstalador antiguo puede desactivarlo.

Consulta las novedades de cada versión en el [historial de cambios](CHANGELOG.md).

En **Ajustes** (icono de la bandeja) está la versión instalada, el botón **Buscar actualizaciones** y la opción de
buscarlas al arrancar. Si hay una versión nueva, **Descargar** abre el instalador de tu sistema: instálalo encima.
Se conservan los ajustes y el registro de lo copiado.

## Desarrollo

Ver [PLAN.md](PLAN.md) y [CLAUDE.md](CLAUDE.md).

```sh
cargo tauri dev                                   # la app
cargo test --manifest-path src-tauri/Cargo.toml   # tests
REVELADO_FAKE_PHONE=/copia/de/tests/fixtures/phone cargo tauri dev   # sin móvil
```

### Publicar una versión

1. Cambia `version` en `src-tauri/tauri.conf.json` (es el único sitio) y anota los cambios en `CHANGELOG.md`.
2. Commit, etiqueta con la misma versión y súbela:
   ```sh
   git tag v0.3.0 && git push origin main v0.3.0
   ```
3. GitHub Actions prueba, genera los instaladores y publica la release. Las versiones con `-beta` salen como pre-release.
   Si la etiqueta no coincide con la versión de `tauri.conf.json`, el workflow falla sin publicar nada.
