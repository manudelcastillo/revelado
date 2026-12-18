# Revelado

App Tauri 2 (Rust) que copia fotos del móvil por MTP/PTP al conectar por USB. Plan completo en PLAN.md; diseño en design/popup.html.

## Reglas
- Cuatro archivos Rust: main.rs, watch.rs, device.rs, import.rs. No crear más sin motivo escrito en el PR.
- Solo device.rs importa mtp-rs. import.rs no toca USB y tiene tests.
- Frontend vanilla en ui/, sin framework, sin bundler, sin npm.
- Nunca escribir en el teléfono. Solo se borra con Mover, archivo a archivo, y solo si import::safe_to_delete lo permite. Cualquier otro borrado en el móvil es un bug.
- Única excepción, decidida por el usuario: Borrar sin copiar, solo en los grupos con `delete_without_copy` (hoy solo Capturas de pantalla), con confirmación propia. Lo comprueba `Phone::delete_without_copy`; no añadir ese permiso a otro grupo sin que el usuario lo pida.
- Las carpetas que se leen salen de `import::GROUPS`. Lo que no está en ningún grupo (copias y stickers de WhatsApp, ocultos) no se lista ni se toca.
- Para probar Mover sin móvil, usar siempre REVELADO_FAKE_PHONE con una copia de los fixtures, nunca una carpeta real.
- Nunca sobrescribir en el destino; siempre .part + comprobar tamaño + renombrar.
- Los estilos salen de los tokens de design/popup.html. No añadir colores, sombras ni tamaños nuevos.
- Textos en español, sin exclamaciones, sin punto final en títulos y botones.
- Para probar sin móvil: REVELADO_FAKE_PHONE=/ruta/carpeta.

## Comandos
- cargo tauri dev
- cargo test --manifest-path src-tauri/Cargo.toml
- revelado --list | --import <carpeta> [--move]
