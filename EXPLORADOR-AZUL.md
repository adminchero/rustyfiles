# Explorador Azul

Explorador de archivos personal, basado en [rustyfiles](https://github.com/gelenmedya/rustyfiles) 1.3.4, de Özer Güzel (Gelen Medya).
Es una versión modificada y **no es oficial**. Se conservan `LICENSE` (MIT) y `THIRD-PARTY-NOTICES.md`.

## Qué cambia

- Nombre, ícono y tema propios, con ajustes ligeros (`explorador-azul/`).
- Inicio por bloques, "Mover a…" y "Enviar" (`crates/rf-app/src/azul.rs`).
- Panel "Mi estilo" (`crates/rf-app/src/estilo.rs`).
- Aviso antes de eliminar algo de una carpeta sincronizada.
- En la lista, las fotos y los videos se ven con su miniatura en vez del icono.
- Al dejar el cursor sobre una foto, un video o un PDF, el cuadro de detalles muestra su miniatura.
- En OneDrive muestra lo que está pendiente de subir, y avisa si OneDrive está cerrado.
- Las marcas que otros programas ponen en los iconos solo se piden en carpetas sincronizadas, para gastar menos al desplazarse.
- No incluye `rustyfiles_dialog.dll` (ventanas de Abrir y Guardar de otros programas): Microsoft Defender lo bloqueó y no se necesita.
- F3 busca y F4 va a la dirección.
- Busca teléfonos solo cuando Windows avisa de un cambio, no cada 5 segundos.
- Al cerrarse termina sin descargar los complementos de otros programas, que a veces dejaban el proceso atascado.
- No se actualiza sola: la actualización del original reemplazaría estos cambios.

## Cómo traer mejoras y arreglos de seguridad del original

1. Revisar las [versiones del original](https://github.com/gelenmedya/rustyfiles/releases). Descargar solo de ese repositorio.
2. En la rama `explorador-azul`:

   ```
   git remote add original https://github.com/gelenmedya/rustyfiles
   git fetch original --tags
   git merge v<versión>
   ```

3. Resolver los conflictos conservando `OWN_BUILD = true` en `crates/rf-app/src/installer.rs`.
4. Subir la rama: GitHub Actions compila y deja la carpeta portátil en "Artifacts".
5. Probar con archivos falsos antes de reemplazar la carpeta `current`. La carpeta `data` guarda los ajustes y no se toca.
