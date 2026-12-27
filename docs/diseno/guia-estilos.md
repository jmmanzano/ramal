# Guía de estilos de Ramal

La guía se aplica a los temas nativos, a los temas importados de VS Code y a las pantallas de repositorio, ajustes, ayuda y operaciones Git. La referencia de código es [theme.rs](../../src/theme.rs), [icons.rs](../../src/icons.rs) y [widgets.rs](../../src/repo/widgets.rs). El diseño editable [ramal.figcraft](ramal.figcraft) contiene el sistema de componentes y el prototipo navegable.

## Abrir el prototipo

Abre [ramal.figcraft](ramal.figcraft) en FigCraft y presenta el flujo **Ramal · Recorrido completo** (empieza en el historial) o **Ramal · Desde el inicio**. También puede abrirse [ramal-prototipo.html](ramal-prototipo.html) en un navegador, sin FigCraft. El prototipo se muestra solo en tema claro, con medidas de ventana de 1400×860. Los datos son ejemplos ficticios y las operaciones Git se simulan.

La barra de pestañas, la barra de herramientas y el panel de ramas son componentes compartidos: sus enlaces se editan una sola vez. Los botones son instancias de un componente por tipo (primario, secundario, peligro, éxito, aviso, neutro e inactivo) y los colores usan la colección de variables «Ramal claro». Los iconos son los SVG de la aplicación.

## Colores

| Rol | Oscuro | Gris | Claro |
|---|---|---|---|
| Fondo de contenido | `#282828` | `#424242` | `#FAFAFA` |
| Panel y barra | `#323232` | `#535353` | `#F0F0F0` |
| Campo | `#242424` | `#454545` | `#FFFFFF` |
| Borde de campo | `#4A4A4A` | `#686868` | `#BABABA` |
| Texto principal | `#DEDEDE` | `#EEEEEE` | `#141414` |
| Texto secundario | `#B2B2B2` | `#D4D4D4` | `#404040` |
| Texto atenuado | `#999999` | `#CCCCCC` | `#6B6B6B` |
| Acción y foco | `#86B3DD` | `#B0CEE8` | `#1764B1` |
| Selección de fila | `#344252` | `#44576B` | `#C6DCF6` |
| Éxito | `#85CAA1` | `#A0DAC0` | `#17733B` |
| Aviso | `#E8B96C` | `#F0CC8B` | `#915E08` |
| Peligro | `#F08B92` | `#FBC0C5` | `#AD2732` |
| Línea de rama remota | `#85A6B9` | `#9FB8C7` | `#1764B1` |

Los temas importados usan sus roles de color. En superficies de acción y etiquetas coloreadas, se elige negro o blanco según el contraste calculado con la luminancia relativa del fondo. La paleta oscura del grafo Git utiliza tonos moderados de azul grisáceo, terracota, verde, violeta, amarillo, turquesa y rosa. El gráfico de ramas conserva las diferencias entre historial local y remoto, las flechas de merge, cherry-pick y revert y los días con fondo alterno. Los colores explícitos de ramas y autores se respetan. El objetivo es 4,5:1 en texto normal y 3:1 para símbolos y líneas esenciales. Usar también símbolos, texto o patrones para indicar estados Git.

## Tipografía y medidas

- Inter regular/medium/semibold. Texto general y botones 12,5 puntos, notas 10,5, títulos de diálogo 15 semibold. JetBrains Mono 12–13 para código, hashes y diffs.
- Separación general de 8 puntos en horizontal y 6 en vertical. Controles de fila de 24 puntos, cabeceras de panel de 30, botones de barra de 28 y botones de diálogo de 30 de altura. Los iconos de fila ocupan 14 puntos dentro de un área de interacción de 24.
- Usar radio 3 en controles pequeños, 4 en controles y etiquetas, 6 en tarjetas y diálogo. Los modales comparten superficie, margen interior de 18, separador, sombra y fondo atenuado.
- Recortar rutas largas con ayuda al pasar el puntero. Los diffs y listas extensas deben desplazar dentro de un rectángulo limitado. Mantener las acciones y el título utilizables al reducir la ventana.

## Componentes y estados

Los botones primarios usan el color de acción y su texto de contraste. Las confirmaciones destructivas usan el color de peligro, explican las consecuencias y ofrecen cancelación. Las acciones secundarias tienen borde y superficie neutra. Los botones de icono usan los SVG registrados en icons.rs, conservan etiqueta traducida y tooltip, y señalan foco con contorno y selección con una línea bajo el icono. Las acciones ambiguas o de consecuencias importantes conservan texto.

Las vistas de Git normal y ramas usan `history-graph` y `branch-timeline`. Los diffs usan `rows-2` (unificado) y `columns-2` (en paralelo), en ese orden y con indicador de selección común. En la vista en paralelo, mostrar Antes y Después, dividir las columnas con una línea visible y permitir desplazamiento horizontal por lado. Marcar los cambios con texto y fondo semántico. La vista previa para IA de commit y PR comparte estos controles y muestra tamaño original, tamaño enviado y ahorro.

## Pantallas y recorridos

| Área | Comportamiento visual |
|---|---|
| Inicio, recientes, apertura, clonado | Acciones con texto, URL y ruta visibles, validación de datos y estado de carga o error |
| Historial, detalle y vista de ramas | Selección visible, referencias identificables, iconos de presentación, carriles suaves |
| Cambios, commit, diffs, comparación, archivos, búsqueda, editor | Secciones claras, selección y diff con separación de lados, identidad y confirmación de alcance |
| Rebase, conflictos, reset, cherry-pick y revert | Acción explícita, origen y destino, resultado y recuperación según operación |
| Ramas, worktrees, stashes, remotos, etiquetas y parches | Prefijos en desplegable, reglas globales/locales, sangría de ramas, confirmaciones para borrado |
| Pull requests gh/gt | Descripción, Archivos y Comentarios con texto. Lista de archivos y diff delimitados, revisión, publicación, cierre y fusión con confirmación |
| Ajustes y configuración del repositorio | Secciones plegables, precedencia explícita de configuración, guardar cambios locales y explicar errores |
| Terminal, SSH, autenticación, ayuda | Acciones visibles y foco, credenciales protegidas, manual y guía por pasos, acceso a ventana independiente |
| Carga, error, vacío, tamaño reducido | Mensaje concreto, salida o reintento, preservar contexto y permitir desplazamiento |

Las pantallas nuevas deben reutilizar los componentes anteriores y probarse en los tres temas. Las pantallas nativas de selección de archivos y autenticación de herramientas externas dependen del sistema operativo.

## Verificación

El prototipo contiene 211 pantallas. La vista de ramas reproduce la de la aplicación con un historial de ejemplo de siete ramas: cada commit se puede seleccionar, hay enlaces de merge, menú de commit, zoom y desplazamiento. Los mensajes emergentes al pasar el ratón por un commit solo se ven al presentar en FigCraft, porque la exportación HTML no incluye superposiciones. En la exportación HTML se comprobó que todas las pantallas son alcanzables desde el historial, que ninguna carece de salida y, en un navegador sin ventana, un recorrido por la barra, el panel de ramas y ambos ajustes. Se revisaron capturas de una muestra de pantallas, no de todas.

Se revisaron capturas reales del historial, la vista de ramas y el diálogo de creación en los temas nativos con un repositorio temporal. Los nuevos permisos empresariales y el esquema de nombres se comprobaron con una política de prueba. Para repetir la verificación, usar `cargo test --locked` y capturas reales con `examples/ui_shot.rs` en un repositorio temporal. Comprobar especialmente el historial, vista de ramas, selector de rama, revisión IA y PR, y los temas oscuro, gris y claro. Los marcos del prototipo son una referencia de diseño con datos de muestra y las combinaciones de contenidos, herramientas externas y sistemas operativos requieren pruebas específicas.
