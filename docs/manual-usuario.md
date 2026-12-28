# Manual de usuario de Ramal

Ramal es un cliente gráfico de Git. Utiliza el Git instalado en tu equipo y respeta su configuración, sus credenciales y sus hooks. Puedes consultar también la ayuda integrada pulsando **F1** o el icono del libro.

En **Situaciones comunes** encontrarás guías paso a paso para resetear una rama, resolver conflictos de una pull request o un rebase, deshacer commits y recuperar cambios. Puedes buscar por título o contenido y abrir la sección directamente desde la paleta de comandos.

Selecciona una guía para ver su diagrama y marca las casillas de los pasos completados. Ramal guarda el progreso de cada guía. Usa **Borrar progreso** para reiniciarlo. Con **Abrir ayuda en una ventana independiente** puedes consultar la guía mientras trabajas en la ventana principal. **Volver al manual** la devuelve a la ventana principal.

## Índice

1. [Instalación y primer inicio](#instalación-y-primer-inicio)
2. [Orientarse en la ventana](#orientarse-en-la-ventana)
3. [Preparar cambios y crear un commit](#preparar-cambios-y-crear-un-commit)
4. [Historial y ramas](#historial-y-ramas)
5. [Comparar y restaurar cambios](#comparar-y-restaurar-cambios)
6. [Editar y buscar archivos](#editar-y-buscar-archivos)
7. [Remotos y colaboración](#remotos-y-colaboración)
8. [Conflictos y operaciones avanzadas](#conflictos-y-operaciones-avanzadas)
9. [Parches, stashes, worktrees y etiquetas](#parches-stashes-worktrees-y-etiquetas)
10. [Mensajes de commit con IA](#mensajes-de-commit-con-ia)
11. [Ajustes, terminal y enlaces](#ajustes-terminal-y-enlaces)
12. [Atajos de teclado](#atajos-de-teclado)
13. [Problemas frecuentes](#problemas-frecuentes)

## Instalación y primer inicio

1. Instala Git y comprueba que esté disponible con `git --version` en una terminal. Ramal necesita el ejecutable de Git para trabajar.
2. Descarga el paquete que corresponda a tu sistema desde la [página de versiones de GitHub](https://github.com/jmmanzano/ramal/releases). En Windows puedes utilizar el instalador o el ejecutable distribuido. En Linux se generan paquetes Debian y RPM. La generación de AppImage está pendiente en el workflow actual. En macOS puedes compilar la aplicación desde el código fuente siguiendo el [README](../README.md#compilación-y-ejecución).
3. Abre Ramal. En la pantalla inicial puedes **abrir** un repositorio existente, **crear** uno nuevo o **clonar** uno remoto. Para clonar necesitarás la URL y, si el servidor lo exige, credenciales.
4. La pantalla inicial recuerda los repositorios recientes. Puedes asignarles etiquetas para encontrarlos por grupos.

En Debian y derivados, instala el paquete descargado con `sudo apt install ./ramal-linux-amd64.deb`. En una distribución que utilice RPM puedes usar `sudo dnf install ./ramal-linux-x86_64.rpm`.

Si ejecutas la aplicación Linux en WSLg, Ramal usa XWayland para el doble clic en la barra de título y el icono en la barra de tareas de Windows. Puedes abrirla con Wayland desde la distribución mediante `RAMAL_WSLG_WAYLAND=1 ramal`.

Para trabajar con repositorios de GitHub o GitLab mediante pull requests o merge requests, instala respectivamente `gh` o `glab` e inicia sesión en la herramienta correspondiente. Para las operaciones Git normales se usa la configuración de Git y SSH del entorno elegido.

## Orientarse en la ventana

- **Parte superior:** pestañas de repositorios y barra de operaciones como actualizar, fetch, pull, push, crear rama, buscar y abrir la terminal.
- **Izquierda:** ramas locales, remotos y sus ramas, worktrees, stashes, solicitudes y tags. El filtro permite encontrar ramas y etiquetas. Los nombres con prefijos como `feature/` o `release/` se agrupan y sus grupos se pueden plegar.
- **Centro:** historial y gráfico; también muestra comparaciones, diferencias, búsqueda en archivos, editor y configuración del repositorio.
- **Derecha:** cambios del árbol de trabajo o detalle del commit seleccionado. Desde aquí se preparan archivos y se escribe el mensaje del commit.

Una pestaña representa un repositorio. Usa **Ctrl+T** para abrir una nueva y **Ctrl+W** para cerrar la actual. En macOS, usa **Cmd** en lugar de Ctrl para los atajos que lo indiquen. Los cambios hechos en una terminal o editor externo se actualizan automáticamente; **F5** fuerza la actualización. La paleta de comandos, con **Ctrl+P**, permite buscar acciones y ramas.

## Preparar cambios y crear un commit

Git distingue los cambios del árbol de trabajo de los cambios **preparados** en el índice. Un commit recoge lo que esté preparado en ese momento.

1. Selecciona la fila de cambios sin confirmar en el gráfico. En el panel derecho aparecen los archivos con conflictos, sin preparar y preparados, según corresponda.
2. Haz clic en un archivo para examinar su diff. Usa su botón de preparar o selecciona varios con las casillas y utiliza la acción de preparación de la selección. Los botones superiores permiten preparar o retirar todos los archivos. El selector cambia entre vista de lista y árbol.
3. Para preparar solo parte de un archivo, abre su diff y utiliza la acción del bloque. También puedes seleccionar líneas; **Mayús+clic** selecciona un intervalo. Del mismo modo puedes retirar de preparación bloques o líneas ya preparados.
4. Escribe un resumen y, si lo necesitas, una descripción. **Historial** reutiliza mensajes escritos antes en este repositorio; se guardan localmente y no se sincronizan. Comprueba la identidad mostrada y pulsa **Commit**. **Ctrl+Intro**, desde los campos del mensaje, también crea el commit. Si no hay nada preparado, esta acción prepara todo antes de confirmar: revisa la lista si solo quieres incluir algunos cambios.
5. Para añadir cambios al último commit, utiliza la opción de modificarlo. Ramal avisa si ese commit ya se publicó.

**Precaución con nombres que contienen `*`, `?` o `[`**: hay un problema conocido al descartar un archivo individual cuyo nombre incluye caracteres de patrones de Git; la operación puede afectar a otros archivos que coincidan. Hasta corregirlo, no uses esa acción para esos nombres.

Las acciones de descarte solicitan confirmación cuando corresponde. **Descartar todos** elimina los cambios sin preparar y los archivos sin seguimiento; examina la selección antes de aceptarlo. El historial de deshacer y rehacer de Ramal cubre, entre otras operaciones, commits, descartes parciales, merges, rebases, resets, checkouts, ramas, tags y stashes. Usa **Ctrl+Z** y **Ctrl+Y** o **Ctrl+Mayús+Z** cuando la operación esté disponible.

## Historial y ramas

El gráfico central muestra los commits y sus referencias. Selecciona un commit para ver su mensaje y archivos a la derecha; pulsa un archivo para ver su diferencia. Usa **↑/↓** para desplazarte por los commits. El historial se carga por páginas de 1500 commits; puedes solicitar commits anteriores hasta el límite de 100 000.

![Historial de commits con el tema claro](../assets/screenshots/historial.png)

**Ctrl+F** abre la búsqueda de mensajes, autores y hashes. Cambia a **Código** para buscar commits que añadieron o eliminaron un texto concreto; **Intro** y **Mayús+Intro** recorren los resultados. El menú contextual de un commit ofrece, entre otras acciones, crear una rama o tag, cherry-pick, revert, reset y rebase interactivo. Las opciones disponibles dependen del estado del repositorio.

Para crear una rama, selecciona el commit base y utiliza el botón de rama o **Ctrl+Mayús+N**. Si está seleccionada la fila de cambios o no hay selección, se utiliza `HEAD`. En el panel izquierdo, haz doble clic en una rama para hacer checkout y clic derecho para ver sus operaciones. Pasando el puntero aparece un ojo para ocultarla del gráfico; su menú permite aislarla. La rama activa permanece visible. El filtro de ramas no elimina referencias Git.

Para integrar un commit, arrástralo sobre la punta visible de una rama local y elige **Merge** o **Hacer cherry-pick**. Si varias ramas comparten la punta, elige la rama de destino. El árbol de trabajo debe estar limpio y no puede haber otra operación en curso. Ramal cambia a la rama de destino si es necesario y permanece en ella si la operación falla. El diálogo no permite hacer cherry-pick de un commit de merge.

Con **Merge … con mensaje…** (clic derecho sobre una rama) escribes el mensaje del merge. Puedes añadir mensajes de los commits que trae la rama, que se muestran primero, o del historial de Ramal, y se crea un commit de merge aunque Git pudiera avanzar la rama; desactiva esa opción para dejar que Git avance sin commit, en cuyo caso el mensaje no se usa.

Con **Preparar el merge sin confirmar**, Git modifica los archivos y el área de preparación, pero deja la fusión pendiente para revisar los cambios, resolver los conflictos y confirmar o abortar la operación. En la vista horizontal, desactiva la mano para arrastrar commits.

![Opciones al arrastrar un commit sobre una rama](../assets/screenshots/arrastrar-commit.png)

**Precaución con el avance rápido desde una etiqueta:** si Git muestra mensajes en español, solo hay archivos sin seguimiento y existen stashes anteriores, esta acción puede aplicar y retirar el stash anterior por error. Hasta corregirlo, evita hacer doble clic en una etiqueta para avanzar la rama en esas condiciones.

### Vista horizontal de ramas

Activa **Ajustes → Apariencia → Vista de ramas** y selecciona la vista **Ramas** en el centro. La rueda desplaza la línea temporal horizontalmente; las flechas izquierda y derecha recorren commits y las de arriba y abajo siguen conexiones entre ramas. Al elegir una rama en el panel izquierdo, el gráfico busca su punta y carga historia adicional si es necesario. Un anillo adicional indica tags: pasa el puntero para verlos. Cada worktree activo tiene una casita junto a su commit: la de esta pestaña aparece rellena y las demás contorneadas. Haz clic en una contorneada para abrir ese worktree en su pestaña.

![Vista horizontal de ramas con el tema claro](../assets/screenshots/historial-ramas.png)

Esta vista es experimental. Git no registra una rama propietaria para cada commit: Ramal asigna visualmente el historial compartido siguiendo primeros padres, con prioridad para `main`/`master`, `develop`/`development` y `release/`. Las líneas de merge representan padres adicionales cuando están cargados. La separación horizontal entre commits es uniforme, no una escala de tiempo. El fondo y la línea diferencian los commits alcanzables desde referencias remotas cargadas de los demás commits locales. La indicación depende del historial y las referencias disponibles tras el último fetch; si falta historia no puede determinarse toda la presencia remota. No cambia el upstream ni el remoto. En el panel izquierdo, las ramas de cada remoto aparecen plegadas por defecto.

Los estilos de ramas pueden configurarse globalmente en Ajustes o para cada repositorio desde su configuración. Para colorear los commits por autor en la vista de ramas, abre **Configuración del repositorio → Colores de autores del repositorio**, activa la opción y marca un autor. Pulsa su muestra para elegir un color de la paleta de las pestañas o abrir **Color personalizado**. Estas preferencias específicas del repositorio se guardan en el directorio Git común y no se sincronizan con `push` o `fetch`.

Los stash cuya base está cargada aparecen en carriles propios; selecciónalos o usa su menú contextual para aplicarlos, recuperarlos o eliminarlos. Las líneas discontinuas del color de acento conectan cherry-picks con su origen y las del color de error conectan reverts con el commit revertido. Estas conexiones requieren la referencia original en el mensaje y que ambos commits estén cargados y visibles; no se deducen a partir del contenido.

Pasa el puntero sobre una conexión de merge, cherry-pick o revert para ver el commit de destino y sus padres u origen. Haz clic derecho sobre la línea para navegar a cualquiera de los commits cargados y visibles.

## Comparar y restaurar cambios

Para comparar dos commits, selecciona el primero y haz **Ctrl+clic** sobre el segundo, o utiliza **Comparar con…** en el menú contextual. La fila de cambios representa el árbol de trabajo. Desde el menú de una rama puedes comparar todas las diferencias o ver únicamente los cambios que la rama añade desde su divergencia, como en una pull request.

Selecciona un archivo de la comparación para abrir su diff. Puedes elegir vista unificada o lado a lado, mostrar el archivo completo o solo los cambios y recorrer bloques con **Alt+↑/↓**. La banda junto al desplazamiento también señala cambios. Para consultar la evolución de un archivo, usa **Historial de archivo** en su menú; **Blame** muestra el último commit que modificó cada línea.

![Comparación lado a lado de un archivo](../assets/screenshots/comparacion.png)

En una comparación puedes restaurar al árbol de trabajo el archivo completo desde uno de los lados, previa confirmación. También puedes aplicar un bloque o líneas seleccionadas del lado elegido. Git rechaza un parche si su contexto no coincide con el contenido actual; los cambios preparados permanecen en el índice. En archivos binarios, nuevos, eliminados o renombrados y comparaciones que ignoran espacios, se ofrece restauración del archivo completo.

## Editar y buscar archivos

El editor integrado modifica archivos de texto UTF-8 del árbol de trabajo. Abre el menú contextual de un archivo y elige **Editar en Ramal**; también puedes hacerlo desde su diff. Edita y guarda con **Ctrl+S**. Los cambios guardados aparecen sin preparar para que puedas revisarlos y añadirlos al índice. El editor permite buscar y reemplazar texto en el archivo y utiliza el tema de código configurado.

En **Todos los archivos**, hacer clic en un archivo muestra sus diferencias en el commit seleccionado. Para modificarlo, usa el menú contextual y abre la versión actual del árbol de trabajo en el editor. Si esa versión ya no existe, el editor mostrará un error.

Para buscar en varios archivos, abre **Buscar en archivos** desde la barra o con **Ctrl+Mayús+F**:

1. Introduce el texto literal y, opcionalmente, una parte de la ruta para filtrar archivos. El texto distingue mayúsculas; el filtro de ruta no.
2. Pulsa el botón de búsqueda o **Ctrl+Intro**. También puedes utilizar solo el filtro para localizar rutas.
3. Abre un resultado para editarlo o introduce un reemplazo y confirma **Reemplazar en archivos**.

La búsqueda cubre archivos rastreados y archivos nuevos no ignorados. Muestra hasta 500 resultados; acota la consulta antes de reemplazar en varios archivos si se supera ese límite. Se admiten archivos UTF-8 de hasta 2 MiB y Ramal comprueba si el archivo ha cambiado en disco antes de guardarlo.

## Remotos y colaboración

- **Fetch** descarga referencias y objetos del remoto; no incorpora por sí mismo los cambios a tu rama de trabajo. Puedes hacerlo desde la barra o desde el menú de un remoto.
- **Pull** obtiene e integra los cambios según la operación elegida. Revisa los avisos si las ramas han divergido o existen conflictos.
- **Push** publica commits. Si la rama no tiene upstream y existen varios remotos, Ramal permite elegir uno; el menú contextual ofrece destinos adicionales. Enviar a otro remoto conserva el upstream existente.
- Desde **Remotos** puedes añadir, editar o eliminar una configuración remota. Eliminar una configuración local no borra el repositorio en el servidor; eliminar una rama remota sí afecta al servidor.

Si Git necesita credenciales HTTPS que no proporciona un gestor, Ramal muestra un diálogo y vuelve a intentar la operación. Las credenciales introducidas se conservan en memoria durante la sesión de la pestaña; el gestor de credenciales de Git puede guardarlas. En macOS y Linux, las preguntas SSH pueden aparecer en un diálogo. Antes de usar una clave protegida desde WSL, desbloquéala en un agente SSH accesible a esa distribución.

Las solicitudes de GitHub y GitLab necesitan `gh` y `glab`, respectivamente, con sesión iniciada. Se utiliza el remoto predeterminado: `origin`, o el primero si no existe `origin`. La selección de un remoto distinto para las solicitudes todavía no está disponible.

### Consultar y aprobar una pull request

Para consultar y aprobar solicitudes de GitHub o Gitea, instala `gh` o `gt` e inicia sesión en la CLI del entorno donde ejecutas Ramal. La cuenta necesita acceso al repositorio y permisos para revisar. Ramal utiliza `origin` o el primer remoto si no existe `origin`.

1. En la sección de pull requests de la barra lateral, haz clic derecho en una solicitud y elige **Detalles de la pull request**. Espera a que se carguen los datos. Se muestran las ramas, el repositorio de origen cuando está disponible, los estados y la descripción. Si falla la consulta, comprueba la sesión y los permisos de la CLI y vuelve a abrir el detalle.
2. Abre **Archivos** para consultar las rutas modificadas y su estado, o **Comentarios** para leer la conversación y los comentarios en línea con su ubicación cuando esté disponible y los resúmenes de revisión. Selecciona un archivo en **Archivos** para ver su diff. Las diferencias tienen un límite de 2 MiB y Ramal avisa si se truncan. La consulta recorre las páginas automáticamente y muestra los errores por separado. GitHub limita la lista a 3000 archivos; al alcanzar ese límite Ramal avisa de que puede estar incompleta.
3. Para una solicitud abierta, pulsa **Aprobar pull request**, escribe un comentario opcional y confirma. GitHub o Gitea reciben la aprobación con la identidad de la CLI. La operación no fusiona la solicitud ni modifica el árbol de trabajo o el índice.
4. Para solicitar cambios o publicar un comentario general, pulsa **Solicitar cambios** o **Publicar comentario**, escribe el texto obligatorio y confirma el envío. Solicitar cambios deja abierta la solicitud. Para GitHub y Gitea, estas acciones publican información con la cuenta de la CLI y dependen de sus permisos.
5. Para cerrar una solicitud abierta sin fusionarla, pulsa **Cerrar pull request**, verifica el host y el número, y elige **Confirmar cierre**. El forge cambia su estado a cerrada, conserva las ramas y no modifica el árbol de trabajo ni el índice. La operación requiere permisos en el servidor.
6. Comprueba el resultado en el detalle. El servidor puede rechazar la revisión por permisos o políticas. En Gitea, aprobar o solicitar cambios puede publicar toda la revisión pendiente, incluidos sus comentarios. Un comentario nuevo puede sustituir el texto de esa revisión.

Las solicitudes de GitLab conservan las acciones existentes, pero este detalle y la aprobación están disponibles para GitHub y Gitea. En modo empresa, la disponibilidad del detalle depende del permiso de pull requests.

### Crear y fusionar pull requests

Para crear una solicitud de GitHub o Gitea desde ramas ya publicadas, pulsa **+** en la sección de pull requests de la barra lateral. En **Crear pull request**, selecciona el remoto y la rama de **Origen** y **Destino**, escribe el título y, opcionalmente, una descripción y pulsa **Crear**. Si faltan ramas, ejecuta fetch para actualizar las referencias remotas. El diálogo utiliza las ramas remotas conocidas, sin hacer push ni cambiar el upstream. Para un fork, los repositorios deben estar en el mismo servidor y compartir nombre. La cuenta de la CLI necesita permisos para crear la solicitud en el destino. Este diálogo crea solicitudes normales, sin opción de borrador.

Para fusionar una solicitud abierta de GitHub o Gitea, abre **Detalles de la pull request**, pulsa **Fusionar pull request**, elige **Commit de merge**, **Squash** o **Rebase** y selecciona **Confirmar fusión**. Ramal fija el commit de origen conocido para que el forge pueda rechazar la operación si la rama cambió. Si falta ese commit, vuelve a abrir el detalle. El servidor aplica sus permisos y reglas, y puede poner la solicitud en cola o fusionarla después. Comprueba el estado de la solicitud para conocer el resultado. Ramal no solicita borrar ramas ni cambia el árbol de trabajo local.

## Conflictos y operaciones avanzadas

En el editor de conflictos, **Mergeador externo** resuelve el archivo con `git mergetool` en su propia ventana. Elige la herramienta en **Ajustes → Herramientas → Mergeador externo**; si está vacío, se usa `merge.tool` de Git.

Cuando un merge, rebase, cherry-pick o revert encuentra conflictos, Ramal muestra un aviso y ofrece abortar la operación. Abre un archivo en conflicto para ver el editor de tres paneles: los dos lados y el resultado editable. Para cada conflicto puedes elegir **Nuestro**, **Suyo** o **Ambos**, o elegir un lado para todo el archivo. Revisa y guarda el resultado, marca el archivo como resuelto y utiliza la acción disponible para continuar o finalizar la operación.

El rebase interactivo permite ordenar commits y elegir `pick`, `reword`, `squash`, `fixup` o `drop`. El más reciente aparece arriba. Reescribir commits publicados puede afectar al trabajo de otras personas; revisa la operación y los avisos antes de continuar. Un `reset --hard` modifica el árbol de trabajo, por lo que Ramal solicita confirmación.

## Parches, stashes, worktrees y etiquetas

- **Parches:** desde el menú de la barra puedes crear o aplicar un archivo `.patch`. Al crear uno, selecciona archivos: recoge su contenido actual respecto a `HEAD`, incluidos preparados, sin preparar, no rastreados y binarios. No exporta conflictos ni submódulos. Al aplicarlo se comprueba primero y se mantiene intacto el índice.
- **Stashes:** guarda todos los cambios o una selección y, si quieres, añade un mensaje e incluye archivos no rastreados. Después puedes consultar, aplicar, hacer pop o eliminar el stash. Git incluye todos los archivos preparados en un stash parcial, por lo que la selección debe incluirlos; un archivo renombrado requiere seleccionar todos los archivos.
- **Worktrees:** añade un árbol de trabajo con una rama existente o nueva, ábrelo en una pestaña o terminal y utiliza su menú para bloquearlo, eliminarlo o limpiar referencias.
- **Tags:** crea etiquetas ligeras o anotadas desde el menú correspondiente. Puedes elegir el remoto al publicarlas o eliminarlas de un remoto desde su menú.

## Mensajes de commit con IA

1. Abre **Ajustes → IA** y activa la función.
2. Selecciona Ollama, Codex CLI, GitHub Copilot CLI o Claude Code CLI. Para Ollama, configura la URL y un modelo instalado. Para las CLI, instala la herramienta e inicia sesión en ella. Ramal consulta los modelos disponibles; si no puede cargar la lista, permite escribir el nombre manualmente.
3. Elige idioma, formato, instrucciones opcionales y tiempo límite. Prepara los cambios que quieras incluir.
4. Pulsa el icono de destellos junto a **Commit**. Ramal genera resumen y descripción y los coloca en sus campos; pide confirmación si ya contienen texto. Revisa ambos campos antes de crear el commit.

El diff preparado se envía al proveedor configurado, que puede ser remoto. La generación no crea un commit ni modifica el índice y rechaza el resultado si los cambios preparados han variado durante la solicitud. Se rechazan diffs de más de 128 KiB, archivos binarios y rutas con nombres que puedan indicar secretos o claves. Esta detección es limitada: revisa el contenido antes de enviarlo. La cancelación descarta el resultado; una petición HTTP ya enviada puede seguir en el servidor hasta terminar o agotar el tiempo límite. Copilot CLI guarda el historial local de sus sesiones en su directorio habitual.

En **modo empresa**, la política del equipo elige el proveedor para cada empresa. Al pulsar el botón de IA de **Commit**, revisa la empresa, el proveedor y los cambios antes de pulsar **Enviar a la IA de la empresa**. Consulta el estado en **Configuración → Seguridad empresarial**. Para instalar la política y elegir el proveedor, consulta la [guía de modo empresa](modo-empresa.md).

## Ajustes, terminal y enlaces

En **Ajustes** puedes cambiar idioma, tema, zoom, columnas del gráfico, avatares, notificaciones, actualizaciones, frecuencia de fetch, terminal e identidades. El tema de código se puede elegir entre estilos incluidos o importar desde una instalación compatible de VS Code o VSCodium. Establece el intervalo de fetch en segundo plano a `0` para desactivarlo. Solo la pestaña visible hace fetch periódico; las demás lo hacen al tomar el foco si su último fetch es más antiguo que ese intervalo. Al abrir un grupo de repositorios, cada uno se actualiza con fetch de forma escalonada. El fetch manual no cambia.

Para ajustar el zoom según el monitor, abre **Configuración → Interfaz → Zoom por resolución** y pulsa **Añadir resolución actual**. Elige un porcentaje y pulsa **Aplicar**. Mueve Ramal a la otra pantalla y repite. Ramal cambia de perfil automáticamente y conserva la escala del sistema como base. Si dos pantallas tienen la misma resolución, comparten perfil. Las pantallas sin perfil usan el **Zoom predeterminado**. Dentro de WSL, Ramal detecta las resoluciones que comunica WSLg o el servidor gráfico utilizado.

La configuración de cada repositorio reúne Git/SSH, enlaces a tareas y estilos de ramas. En Windows, Ramal detecta las carpetas de distribuciones WSL y utiliza su Git y configuración SSH; puedes elegir otro entorno, ejecutable Git o archivo SSH en la configuración del repositorio y reiniciar para aplicar el cambio. La gestión SSH de Ajustes permite crear claves RSA de 4096 bits mediante `ssh-keygen` y editar la configuración del entorno elegido.

Para enlaces a tareas, crea una plantilla de URL en Ajustes, por ejemplo `https://empresa.atlassian.net/browse/{task}`, y asígnala al repositorio. El menú contextual de una rama puede extraer una clave como `NPH-12536` y abrirla en el navegador elegido.

La terminal integrada abre una shell en el directorio del repositorio y permite varias pestañas. **Ctrl+C** copia si hay selección; si no la hay, se envía a la shell. **Ctrl+Mayús+C** copia la selección.

## Atajos de teclado

En macOS sustituye **Ctrl** por **Cmd**. Los atajos dependen del panel enfocado; los de un menú contextual actúan sobre el elemento cuyo menú está abierto.

| Atajo | Acción |
| --- | --- |
| F1 / F5 | Abrir la ayuda / actualizar el repositorio |
| Ctrl+T / Ctrl+W | Abrir / cerrar pestaña |
| Ctrl+Mayús+T | Reabrir la última pestaña cerrada |
| Ctrl+P | Abrir la paleta de comandos |
| Ctrl+F | Buscar commits; en el editor, enfocar la búsqueda |
| Ctrl+Mayús+N | Crear rama desde el commit seleccionado o `HEAD` |
| Ctrl+Mayús+C | Copiar el nombre de la rama seleccionada en la barra lateral o el hash del commit seleccionado en el gráfico |
| Ctrl+clic en un commit | Comparar con el commit seleccionado |
| Ctrl+Intro | Crear commit desde los campos del mensaje; buscar desde el buscador de archivos |
| Ctrl+Mayús+F | Abrir búsqueda en archivos |
| Ctrl+H / Ctrl+L | En búsqueda en archivos: enfocar reemplazo / filtro de rutas |
| F3 / Mayús+F3 | Coincidencia siguiente / anterior en el editor |
| Ctrl+S | Guardar el archivo en el editor |
| Alt+1 / Alt+2 / Tab | Enfocar lista de cambios / diff / alternar entre ambos |
| Ctrl+Mayús+H / Ctrl+Mayús+B | Historial de archivo / blame |
| Alt+↑ / Alt+↓ | Cambio anterior / siguiente en el diff |
| Ctrl+Z / Ctrl+Y | Deshacer / rehacer |
| Esc | Cerrar la vista o búsqueda activa cuando corresponda |

## Problemas frecuentes

**No aparece Git o falla una operación.** Comprueba `git --version` en el mismo entorno en el que ejecutas Ramal. Consulta el mensaje de error, la configuración del repositorio y las credenciales de Git. En Windows, revisa si la carpeta usa Git local o el de WSL.

**No veo una rama o un commit.** Comprueba el filtro y el ojo del panel izquierdo, y recupera las ramas ocultas si es necesario. Carga commits anteriores; el gráfico solo puede dibujar historia que haya cargado y tiene un límite de 100 000 commits.

**El push pide credenciales o falla por SSH.** Comprueba la URL y el remoto elegidos, el gestor de credenciales o el agente SSH de ese entorno. En WSL, la clave debe estar disponible para los procesos de la distribución.

**La IA no encuentra modelos o no puede autenticarse.** Comprueba que el proveedor y la CLI elegidos funcionen con la cuenta y el entorno de la aplicación. Usa **Actualizar modelos** o introduce el modelo manualmente si falla la consulta. La disponibilidad de modelos depende del proveedor y de la cuenta.

**No puedo guardar o aplicar un cambio.** Si un archivo cambió externamente, vuelve a abrirlo y revisa su contenido. Si falla la aplicación de un bloque de comparación, el contexto puede haber cambiado: revisa el diff actual antes de volver a intentarlo.

En el diálogo de creación de PR, **Generar con IA** prepara un título y una descripción a partir del diff entre las ramas publicadas. Revisa el diff y confirma su envío al proveedor configurado. El resultado sustituye los campos actuales y se puede editar antes de crear la PR. Esta opción usa la configuración personal de IA. En modo empresa necesita los permisos de IA personal y pull requests.
