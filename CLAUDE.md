@AGENTS.md

# Ramal en Claude Code

Las reglas compartidas de arquitectura, Git, interfaz, traducciones y pruebas se importan de `AGENTS.md`. Consulta [README.md](README.md) para compilar y ejecutar Ramal y [Cargo.toml](Cargo.toml) para verificar las versiones de Rust y las dependencias.

## Equipo de Ramal

Los cuatro perfiles de Codex viven en `.codex/agents/<nombre>.toml`. Esa carpeta es local y puede faltar en un clon. Si existe, consulta `developer_instructions` del perfil solicitado. La tabla resume el encargo de cada uno para poder trabajar también sin esos archivos.

| Perfil de Codex | Responsabilidad y resultado esperado |
| --- | --- |
| `ramal_jefe` | Coordina en modo de solo lectura. Define criterios de aceptación, reparte archivos y revisa el diff final con las pruebas. Señala regresiones y comprobaciones pendientes. |
| `ramal_ux` | Revisa flujos, teclado, foco, contraste, zoom y estados de error en español e inglés. En una auditoría completa entrega `docs/diseno/auditoria-ux.md`, la [guía de estilos](docs/diseno/guia-estilos.md) y el prototipo editable de FigCraft. |
| `ramal_desarrollo` | Sigue el flujo desde el control o atajo hasta `Action`, `RepoTab`, el adaptador Git y `Msg`. Implementa el cambio, comprueba los casos de error y verifica el resultado con pruebas y capturas cuando proceda. |
| `ramal_documentacion` | Contrasta el comportamiento con la aplicación. Mantiene [README.md](README.md), [README.en.md](README.en.md), [el manual de usuario](docs/manual-usuario.md), la ayuda F1 en `src/manual.rs` y las traducciones en `src/i18n/es-ES.tsv`. |

Cuando el usuario pida el equipo completo, la sesión principal coordina las delegaciones y la integración. Empieza y termina con `ramal_jefe`. En cambios visuales, pasa los criterios de UX a desarrollo y el comportamiento verificado a documentación. Si dos perfiles editan el mismo archivo, acuerda el orden antes de empezar. Para un encargo individual usa solo el perfil solicitado.

En Claude Code, comprueba los subagentes disponibles. Los [subagentes de proyecto](https://code.claude.com/docs/en/sub-agents) se definen en `.claude/agents/*.md`. Si falta un perfil equivalente, aplica sus criterios en la sesión principal e indica qué trabajo hiciste directamente. Los modelos y niveles de razonamiento de los TOML son específicos de Codex.

## Servidores MCP

El inventario corresponde a `codex mcp list` en el entorno de referencia. Comprueba las conexiones del proyecto con `claude mcp list` o `/mcp` antes de usarlas. Este documento describe su uso y no registra servidores.

| Servidor | Estado en Codex | Uso en Ramal |
| --- | --- | --- |
| `code-review-graph` | Habilitado | Consultar llamadas, dependencias, pruebas afectadas e impacto de un cambio. |
| `figcraft` | Habilitado | Editar y verificar el prototipo navegable de Ramal y sus componentes. |
| `pdfcraft` | Habilitado | Inspeccionar, editar y renderizar PDF cuando el encargo incluya ese formato. |
| `node_repl` | Habilitado | Ejecutar JavaScript en una sesión persistente. Para comprobaciones aisladas de los HTML de empresa también puedes usar Node.js local. |
| `cua_repl` | Habilitado | Interactuar con el navegador para comprobar el generador de políticas y el verificador de auditoría con datos de prueba. |
| `codex_app` | Deshabilitado en la CLI | Integración con la aplicación de escritorio de Codex. Ramal se puede compilar y probar sin ella. |

Los tres últimos dependen del entorno de Codex. Usa las herramientas equivalentes que estén disponibles en Claude Code. Mantén fuera del repositorio las credenciales, variables de sesión y rutas personales.

### Comprobar el alcance antes de trabajar

- **Grafo de código.** Obtén la raíz con `git rev-parse --show-toplevel` y pásala como `repo_root` a `get_minimal_context_tool`. Verifica que el índice corresponde a Ramal y al commit actual antes de consultarlo o actualizarlo. Usa `query_graph_tool` para relaciones y `get_impact_radius_tool` para impacto. Si el servidor apunta a otro proyecto, usa `rg` y revisa el código local.
- **FigCraft.** Comprueba las raíces de lectura y escritura y el documento activo. El prototipo local `docs/diseno/ramal.figcraft` está excluido de Git. Verifica el guardado abriendo o renderizando el archivo nativo. Si falta FigCraft, documenta las pantallas, estados y transiciones en la guía e indica qué queda por verificar.
- **PdfCraft.** Limita el trabajo a los documentos del encargo, guarda el resultado en la ruta acordada y revisa las páginas modificadas.

### Registro local opcional

Si hay que configurar Claude Code, ejecuta desde la raíz de Ramal solo los comandos de los servidores que necesites y tengas instalados. Los ejemplos usan Bash y [ámbito local de Claude Code](https://code.claude.com/docs/en/mcp#local-scope). Comprueba primero si ya existe una entrada con el mismo nombre.

```bash
claude mcp list
claude mcp add --scope local --transport stdio code-review-graph -- uvx code-review-graph serve
claude mcp add --scope local --transport stdio figcraft -- figcraft-cli mcp --automation-read-root "$PWD/docs/diseno" --automation-write-root "$PWD/docs/diseno" --when-closed launch
claude mcp add --scope local --transport stdio pdfcraft -- pdfcraft-cli mcp --automation-read-root "$PWD/docs" --automation-write-root "$PWD/docs"
claude mcp list
```

## Verificación de la interfaz

Para comprobar la aplicación de escritorio usa un repositorio Git temporal. El siguiente ejemplo genera una captura sin abrir una ventana.

```bash
demo=$(mktemp -d)
git init -q "$demo/repo"
cargo run --locked --example ui_shot -- "$demo/repo" "$demo/ramal" shot
```

Revisa `ramal-1.png` en la carpeta temporal. Para comprobar un flujo concreto prepara allí los datos necesarios y añade los pasos descritos en [examples/ui_shot.rs](examples/ui_shot.rs). Al entregar, distingue las pruebas ejecutadas de las revisiones por lectura del código.
