# Guía para trabajar en Ramal

## Proyecto y tecnología

Ramal es un cliente Git de escritorio, fork independiente de Gitcraft. Está escrito en Rust (edición 2024; versión mínima en `Cargo.toml`) y usa `eframe`/`egui` para la interfaz. Funciona en Linux, Windows y macOS y ejecuta el Git instalado; no sustituye su modelo, configuración, credenciales ni hooks. Conserva los avisos de copyright, licencias y atribución del proyecto original.

Consulta el README para las funciones, limitaciones, dependencias de sistema, estructura detallada y empaquetado. Mantén ese documento y, cuando corresponda, el manual integrado `src/manual.rs` actualizados al cambiar comportamientos visibles.

## Arquitectura

- `src/app.rs` administra la aplicación, pestañas, repositorios, ajustes y estado persistente general. `src/repo/mod.rs` concentra el estado de cada pestaña de repositorio, la actualización, operaciones y deshacer/rehacer.
- `src/git.rs` es el adaptador de la CLI Git y analiza sus respuestas. Reutiliza sus funciones de ejecución y conversión de rutas en vez de lanzar Git directamente desde la interfaz: gestionan el entorno, credenciales y los backends local/WSL.
- Las vistas de `src/repo/` construyen la interfaz egui y encolan `Action`; `RepoTab` aplica las acciones y recibe resultados de trabajo en segundo plano mediante `Msg` y canales. Mantén las operaciones lentas fuera del hilo de interfaz y protege las respuestas asíncronas frente a resultados obsoletos cuando corresponda.
- `src/graph.rs` calcula el grafo habitual; `src/repo/graph_view.rs` dibuja el historial y la vista de ramas experimental. `src/branch_styles.rs`, `src/author_colors.rs`, `src/branch_history.rs` y `src/repo/history_view.rs` gestionan estilos y preferencias relacionados. `src/repo/branch_filter.rs` controla ramas ocultas o aisladas.
- El historial se carga por páginas (`git::LOG_PAGE`) y tiene un límite (`MAX_HISTORY`). Conserva la selección y trata correctamente padres y referencias aún no cargados. El árbol de trabajo usa `WIP_HASH` como fila sintética de interfaz, no como objeto Git.
- `src/settings.rs` contiene ajustes serializados con valores por defecto compatibles con configuraciones anteriores. Los datos locales de repositorio se guardan bajo `ramal/` en el directorio Git común, resuelto mediante `git rev-parse --git-common-dir`; contempla worktrees y errores de lectura/escritura. Estos archivos no se sincronizan con push/fetch.
- La terminal, los temas y las integraciones con forges, SSH y escritorio tienen módulos propios. Reutiliza `src/repo/widgets.rs`, `src/theme.rs` e `src/icons.rs` para mantener consistencia visual.

## Convenciones importantes

- El historial Git es un grafo: Git no asigna de forma exclusiva un commit a una rama. La vista experimental usa primer padre para los carriles y el resto de padres para merges; diferencia hechos registrados de inferencias y no inventes commits ni relaciones. Contempla ramas con la misma punta, fast-forward, rebase, historia parcial y commits ausentes.
- No cambies silenciosamente la sincronización, el upstream ni el remoto de un usuario. Hay repositorios con varios remotos; usa la configuración y las elecciones explícitas del usuario. La integración de pull/merge requests tiene limitaciones documentadas en el README.
- Conserva las garantías de las operaciones existentes: confirmaciones para acciones destructivas, tratamiento de conflictos, credenciales, undo/redo cuando sea aplicable y uso seguro de argumentos Git. No asumas que una ruta, nombre de rama o remoto es seguro para interpolar en una shell.
- La interfaz admite inglés y español. Usa `crate::i18n::tr` o `message` y añade las cadenas correspondientes a `src/i18n/es-ES.tsv`, respetando los marcadores de las plantillas. Evita cadenas de interfaz sin traducir.
- Sigue los patrones existentes de egui, accesibilidad, navegación por teclado y temas. Cuando un cambio afecte a la interfaz, comprueba los estados vacío, cargando y con errores, además de tamaños y desplazamiento. `examples/ui_shot.rs` permite capturas sin ventana; úsalo con un repositorio de prueba y revisa las imágenes antes de incorporarlas.
- Evita dependencias nuevas salvo que aporten una ventaja clara. El proyecto prohíbe `unsafe` y configura Clippy para rechazar `unwrap`, `expect` y `panic`; sigue el estilo Rust existente.
- Ten en cuenta las diferencias de rutas, procesos y herramientas de Windows, macOS, Linux y WSL. Los recursos de Windows están en `build.rs` y `packaging/windows/`; no elimines las licencias o la atribución al ajustar el instalador.

## Comprobaciones y distribución

- Para cambios de Rust, ejecuta las comprobaciones pertinentes; la CI usa `cargo test --locked` y `cargo build --release --locked` en Linux y Windows. Usa `cargo fmt --check` y `cargo check --locked` cuando proceda.
- Añade pruebas que cubran el comportamiento y las regresiones relevantes, especialmente para análisis Git, persistencia y operaciones de historial. Usa repositorios temporales para pruebas que escriban en Git; no modifiques el repositorio de trabajo ni remotos reales como efecto secundario.
- La versión de la aplicación procede de `Cargo.toml` y `Cargo.lock`. El flujo de `.github/workflows/build.yml` comprueba que las etiquetas publicadas coincidan con `v` + versión y genera paquetes de Linux y Windows. No publiques ni crees etiquetas salvo petición explícita.

## Agentes de Codex

Cuando el usuario pida trabajar con el equipo de Ramal, usa `ramal_jefe` para definir el alcance y revisar la entrega. La sesión principal coordina las delegaciones a `ramal_ux` (auditoría, guía de estilos y FigCraft), `ramal_documentacion` (documentación técnica y manual de usuario) y `ramal_desarrollo` (implementación y verificación). Activa solo los perfiles necesarios y ordena los cambios si coinciden en los mismos archivos. Para un encargo de un solo perfil, puedes delegar directamente. Las instrucciones y ejemplos de uso están en [.codex/README.md](.codex/README.md).
