# Cambios

Formato: versión, fecha y lo que cambia para quien usa la app. Versiones con [semver](https://semver.org/lang/es/).

## 0.3.0 · 2026-12-19

### Instalación en Windows

- Si tienes la 0.1.0-beta en su carpeta original, el instalador redirige el inicio automático y los accesos del menú Inicio y del escritorio que aún abran la beta. También funciona si ya instalaste la 0.2.0 y quedaron accesos antiguos.
- Si la beta está abierta, espera a que terminen las transferencias, elige **Salir** en la bandeja y pulsa **Reintentar**. El instalador no fuerza el cierre de la beta.
- La migración se aplica al perfil que ejecuta el instalador. Respeta el inicio automático desactivado y los accesos personalizados. Conserva la instalación anterior, los ajustes y el registro de archivos copiados.

### Actualizaciones

- Si GitHub limita las consultas, Ajustes muestra la hora local a partir de la que se puede volver a intentar. Hasta entonces, Revelado evita repetir la petición.
- Al arrancar, Revelado reutiliza durante una hora el resultado de la última comprobación. El botón Buscar actualizaciones sigue consultando GitHub en el momento si hay cuota disponible.

## 0.2.0 · 2026-12-19

**Si usas la 0.1.0-beta en Windows**, desinstálala primero desde Configuración → Aplicaciones. La beta se instalaba en tu carpeta de usuario. La versión 0.2.0 se instala en `C:\Program Files\Revelado` para todo el equipo y pide permiso de administrador.

### Transferencias

- La ventana indica si está copiando, moviendo o borrando archivos. El contador muestra cuántos lleva y cuántos hay en total.
- El nombre del archivo y la carpeta de destino aparecen en líneas separadas. Las rutas largas conservan el final y la extensión del archivo. Al pasar el puntero se puede leer el texto completo.
- La barra avanza con suavidad y comunica el porcentaje a los lectores de pantalla. Si los archivos no tienen tamaño, el progreso se calcula por número de archivos.
- El tiempo restante aparece junto a Cancelar. La estimación espera a tener una muestra suficiente y desaparece al terminar.

### Ventana y accesibilidad

- Se corrige el doble borde de las esquinas en Windows al desactivar la sombra nativa.
- Mejoran el contraste en los temas claro y oscuro, la alineación de las filas y la lectura de las cantidades y los grupos seleccionados.
- El foco del teclado se mantiene al marcar grupos y al actualizar el progreso. Los ajustes de tamaño ya no vuelven a activar la ventana.
- La interfaz respeta la preferencia del sistema para reducir el movimiento.

### Rendimiento y mantenimiento

- Durante una transferencia solo se actualizan los datos que cambian. La ventana y el botón Cancelar se mantienen entre archivos.
- Se liberan las miniaturas al sustituir la lista de archivos, descartar el aviso o desconectar el teléfono.
- Se unifican los estilos de los controles y la configuración del ancho de la ventana.
- Se añaden pruebas de interfaz para el progreso, el foco, el tiempo restante y la liberación de miniaturas.

## 0.1.0-beta · 2026-12-18

Primera versión de prueba.

- Detecta el móvil al conectarlo por USB y avisa de lo nuevo.
- Grupos de carpetas: cámara, capturas de pantalla, WhatsApp fotos y vídeos, WhatsApp documentos y audios, descargas y otras apps.
- Copiar, Mover (copia, comprueba y borra del móvil) y Borrar capturas sin copiar.
- Ordena en `Imágenes/Móvil/AAAA/AAAA-MM`, con una subcarpeta por grupo.
- Ajustes: carpeta de destino, iniciar con el sistema, grupos que avisan al conectar y búsqueda de actualizaciones.
- Instaladores para Windows (.exe) y Linux (.deb, .AppImage).
