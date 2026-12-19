# Capturas de la fase 4

Cada estado en tema claro y oscuro, a 360 px, generadas desde `ui/` con datos de ejemplo
(Chrome sin ventana, `prefers-color-scheme` forzado). Comparadas con `design/popup.html`.

| Estado | Archivos |
|---|---|
| 1 · Al conectar | `1-found-*.png` |
| 1b · Al pulsar Mover | `1b-confirm-*.png` |
| 1c · Al pulsar Borrar en Capturas | `1c-borrar-*.png` |
| 2 · Copiando | `2-progress-*.png` |
| 3 · Terminado (tras mover, tras borrar) | `3-done-*.png`, `3-borradas-*.png` |
| 4 · Bloqueado | `4-locked-*.png` |
| 5 · Otra app usa el teléfono, sin espacio, desconectado | `5-busy-*.png`, `5-space-*.png`, `5-gone-*.png` |
| Ajustes (con búsqueda de actualizaciones) | `ajustes-*.png` |
| Versión nueva al arrancar | `actualizar-*.png` |

Diferencias con el diseño, a propósito:

- Estado 2: sin la miniatura del archivo en curso; pedirla al teléfono por cada archivo frena la copia.
- Errores sin teléfono abierto (otra app lo tiene) ponen "Teléfono" en la cabecera: aún no se sabe el modelo.
- Estado 1 con grupos de carpetas (no está en el diseño): una fila por grupo con casilla, con el estilo de las filas de carpetas del estado 3. La cifra grande suma solo lo marcado.
- 1c (borrar capturas sin copiar) copia el formato de 1b. `Enter` vuelve atrás; borrar exige pulsar el botón.
- Ajustes no está en el diseño: reutiliza la fila de destino (`.dest`) y los botones, sin estilos nuevos.
- En Windows se desactiva la sombra nativa para evitar el segundo borde. El contorno de la ventana transparente se dibuja en CSS.
