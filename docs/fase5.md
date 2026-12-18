# Fase 5 · Empaquetado y CI

`.github/workflows/release.yml`: al subir una etiqueta `v*` comprueba que coincide con la versión,
corre `cargo test` en `ubuntu-22.04` y `windows-latest` y publica una release con:

- Windows: instalador NSIS (`.exe`)
- Linux: `.deb` (depende de `libmtp-common`, que trae las reglas udev del USB) y `.AppImage`

Sin `.msi`: el formato MSI solo admite versiones numéricas y la app usa `0.1.0-beta`.

La versión está solo en `src-tauri/tauri.conf.json` (`Cargo.toml` no la lleva). Pasos para publicar: README.md.

La release se publica directamente (no como borrador) porque la app la busca en la API pública de GitHub,
que no enseña borradores. Las versiones con `-` salen como pre-release; la app también las ofrece.

## Firma, pendiente

Nada está firmado. Lo que haría falta:

- **Windows**: un certificado de firma de código (OV o EV). Sin él, SmartScreen avisa al instalar.
  En Tauri: `bundle.windows.certificateThumbprint` (certificado en el almacén de la máquina de CI)
  o `bundle.windows.signCommand` (para firmar con Azure Trusted Signing o similar), más los secretos en GitHub.
- **Linux**: no hace falta para `.deb` ni `.AppImage` instalados a mano. Para un repositorio apt, una clave GPG.
- **Actualizaciones**: hoy la app solo avisa y abre el instalador en el navegador. Instalar desde la propia app
  (`tauri-plugin-updater`) exigiría una clave de firma propia (`TAURI_SIGNING_PRIVATE_KEY`) guardada como secreto.

## Pendiente conocido

- En Windows, el ejecutable de release no tiene consola, así que `revelado --list` / `--import` no
  enseñan nada. Para la CLI en Windows, usar la build de depuración (`cargo run -- --list`).
