# Propuesta de diseño de Ramal

El archivo editable [ramal.figcraft](ramal.figcraft) contiene una propuesta para homogeneizar las pantallas de Ramal 1.3.2. Se ha creado mediante el servidor MCP de FigCraft en modo headless. Sus marcos representan flujos y estados de referencia; no son una captura exacta ni todos los diálogos o sus combinaciones. Los textos, formas y controles se pueden editar como capas. La barra principal y el panel de ramas son componentes con instancias compartidas; las cuatro muestras de botón son componentes maestros, todavía sin vincular al resto de botones.

## Inventario del archivo

- Inicio, repositorios recientes y clonado.
- Historial y detalle, preparación y commit, ramas horizontales, diffs, comparación y conflictos.
- Historial de archivo, todos los archivos, búsqueda y reemplazo, editor, configuración del repositorio y ajustes generales.
- Terminal, ayuda, estado vacío y errores, confirmación destructiva y espacio reducido.
- Remotos, stashes, worktrees, solicitudes, etiquetas, parches, rebase, credenciales y creación de rama.

Las pantallas de ajustes y operaciones se han simplificado para mostrar su jerarquía; las opciones de cada diálogo deben completarse contrastando la implementación antes de llevarlas a producción. La vista de espacio reducido es un esquema dentro de un marco de 1200 píxeles, no una prueba real a 960 píxeles. Los estados de hover, foco, carga, error y teclado requieren variantes adicionales y validación funcional.

## Lenguaje visual de referencia

| Rol | Oscuro del proyecto | Uso |
| --- | --- | --- |
| Fondo | `#282828` | Lienzo detrás de paneles y contenido secundario |
| Superficie | `#323232` | Paneles y barras |
| Borde | `#1E1E1E` | Separadores y contornos |
| Texto | `#DEDEDE` | Contenido principal |
| Texto secundario | `#B2B2B2` | Metadatos y ayuda |
| Acción principal | `#378EF0` | Acción elegida y foco |
| Éxito | `#5CC47A` | Añadidos y resultado satisfactorio |
| Aviso | `#E8B046` | Conflictos y decisiones pendientes |
| Peligro | `#EC5B62` | Eliminaciones y consecuencias irreversibles |
| Carril | `#B780E8` | Diferenciar una rama del gráfico; no expresa éxito ni error |

La paleta se basa en los valores del tema oscuro en [theme.rs](../../src/theme.rs); el morado del carril es una muestra de categoría visual, no un token semántico de estado. Los temas claro y gris e importados siguen pendientes de maquetar y validar. Los carriles del grafo, estados Git y acciones tienen significados distintos y deben seguir distinguiéndose además del color.

Las capas usan Inter y JetBrains Mono, las familias del proyecto. La generación usó las fuentes de `assets/fonts` mediante una configuración temporal de Fontconfig: para reproducirlas en otro equipo deben estar instaladas o accesibles para FigCraft. Los iconos de la barra son vectores editables derivados de los SVG Lucide del repositorio; otras partes todavía emplean símbolos de texto provisionales y deben sustituirse por los iconos de [icons.rs](../../src/icons.rs).

El archivo utiliza componentes para la barra principal y el panel de ramas, con instancias compartidas en los marcos. Incluye cuatro componentes de botón como muestras; los botones de los marcos todavía no son instancias de esos maestros. Los estados de hover, foco, carga, error y teclado requieren variantes adicionales. Estandarizar los controles partiendo de [widgets.rs](../../src/repo/widgets.rs); ampliar el área interactiva de iconos sin necesidad de aumentar el tamaño del dibujo. Cada control debe disponer de etiqueta accesible y estado de foco visible.

## Patrones y estados

- **Repositorio:** apertura y clonado con carpeta y URL visibles, estados vacío/cargando/error y errores que permitan reintentar sin borrar datos introducidos.
- **Historial y ramas:** mostrar selección y referencia, conservar el contexto de la rama y permitir distinguir carriles, selección y filtro. Si una búsqueda coincide dentro de un grupo plegado, mostrar el resultado.
- **Preparación y commit:** separar claramente sin preparar y preparado; mostrar el alcance del botón (selección o todos), identidad, resumen y descripción. La selección parcial debe identificar bloque y líneas.
- **Diff y comparación:** diferenciar lado anterior y posterior; indicar sobre qué lado se restaura y que el resultado afecta al árbol de trabajo. Mostrar mensajes de contexto incompatible sin perder la selección.
- **Conflicto:** identificar los dos lados, mostrar el resultado y el número de bloques sin resolver; solo permitir finalizar cuando los bloques estén resueltos.
- **Acción destructiva:** indicar archivo(s) afectados, qué se pierde, si es recuperable y un botón para cancelar. Las capturas son propuestas de interfaz; las operaciones reales deben respetar las garantías Git.
- **Error y carga:** conservar contenido y contexto, explicar el fallo sin exponer credenciales y ofrecer reintento o salida; cada panel debe contemplar estado vacío, actividad y error.
- **Ventana estrecha y zoom:** conservar acceso a la operación principal, plegar paneles de manera explícita y probar textos extensos en español e inglés con zoom y teclado.

## Comprobación y límites

Se verificó la apertura del archivo guardado con `figcraft-cli info`. Se creó un repositorio temporal con ramas, commits, un archivo preparado y otros sin preparar; `examples/ui_shot.rs` permitió observar el historial y un diff reales. Se exportaron y revisaron los marcos correspondientes en FigCraft. Las demás pantallas se basan en el código y el README y son bocetos, no reproducciones verificadas. No se ha hecho una sesión de prueba con usuarios ni con lector de pantalla. Antes de implementar, comprobar las pantallas reales, temas claro/oscuro/gris, navegación por teclado, traducciones y diseños estrechos.
