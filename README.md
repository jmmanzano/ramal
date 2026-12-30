<p align="center"><img src="assets/app-icon/ramal-256.png" width="128" alt="Ramal"></p>

# Ramal

**Idioma / Language:** [🇪🇸 Español](README.md) · [🇬🇧 English](README.en.md)

Ramal es un cliente visual de Git desarrollado como un fork independiente de [Gitcraft](https://github.com/Vancete/gitcraft), de Vancete. El fork parte de la versión **0.4.1**, en el commit [`49d275c248a7ce6d4a152de7173163f4d39a51ee`](https://github.com/Vancete/gitcraft/commit/49d275c248a7ce6d4a152de7173163f4d39a51ee).

Está escrito en Rust con [egui/eframe](https://github.com/emilk/egui), la misma base técnica de la suite ArtCraft. Funciona en Windows, Linux y macOS y utiliza el comando `git` instalado, por lo que respeta la configuración, las credenciales y los hooks habituales.

**Manual de usuario:** consulta la [guía completa en español](docs/manual-usuario.md) o pulsa **F1** en la aplicación.

## Versionado

Desde la raíz, ejecuta `scripts/bump-version.sh fix`, `minor` o `major`. En Windows usa `./scripts/bump-version.ps1 fix` con el nivel deseado. Se requiere Python 3. Añade `--dry-run` para previsualizar el cambio. Los scripts actualizan Cargo.toml, Cargo.lock y el instalador Windows. No crean commits ni etiquetas.

Para preparar la candidata de la siguiente versión mayor, usa `scripts/bump-version.sh rc`; si ya existe una candidata, incrementa su número. `scripts/bump-version.sh release` elimina el sufijo de una candidata y prepara la versión estable. En Windows se usan los mismos argumentos con el script PowerShell. La versión RPM usa `~rc.N` para ordenar la candidata antes de la versión final.

En Ajustes → General → Canal de actualizaciones puedes elegir **Estable** (predeterminado) o **Más reciente**, que también incluye candidatas publicadas en GitHub. Cambiar de canal inicia una nueva comprobación si las actualizaciones están habilitadas. Las candidatas se publican como preliminares y, cuando el repositorio APT esté configurado, van a la distribución `unstable`, no a la `stable`.

## Capturas

Historial de commits con el gráfico de ramas y el detalle de un commit:

![Historial de commits y gráfico de ramas en Ramal](assets/screenshots/historial.png)

Vista de ramas horizontal, experimental:

![Vista experimental de ramas en Ramal](assets/screenshots/historial-ramas.png)

Al arrastrar un commit sobre la punta de una rama, elige entre merge y cherry-pick o prepara el merge sin confirmarlo:

![Diálogo para aplicar un commit a una rama](assets/screenshots/arrastrar-commit.png)

Historial de un archivo, con los commits que lo han modificado:

![Historial de revisiones de un archivo en Ramal](assets/screenshots/historial-archivo.png)

Comparación de un archivo lado a lado, con el detalle del commit a la derecha. También puedes abrir las diferencias en una ventana independiente:

![Comparación de archivos en Ramal](assets/screenshots/comparacion.png)

## Funciones destacadas de Ramal

- **Interfaz en español e inglés:** selecciona el idioma en Ajustes → General → Idioma. La elección se guarda para futuras sesiones.
- **Gráfico personalizable:** activa los fondos de color para distinguir las filas de commits y crea reglas por nombre o patrón de rama, como `main` o `feature/*`, para elegir el color, el grosor y el tipo de línea. Las reglas pueden ser globales o específicas de un repositorio.
- **Vista de ramas experimental:** activa o desactiva esta opción en Ajustes → Apariencia → Vista de ramas y cambia entre el gráfico habitual y una línea temporal horizontal por ramas. La vista elegida se recuerda por repositorio en el directorio Git común. El eje X muestra la fecha de autor por días, sin horas, con fondos alternos suaves. Los commits mantienen su orden y se espacian dentro de cada día, y cada carril sigue el primer padre hasta encontrar historial compartido. Los padres adicionales de un merge se conectan con líneas verdes continuas y una flecha hacia el borde del commit de merge. Las ramas cuyos intervalos no coinciden comparten fila y una banda sombreada delimita cada una. La referencia remota de seguimiento se agrupa con la rama local y un círculo señala su punta. Las ramas remotas del mismo nombre que apuntan a esa misma punta comparten también el carril. Si no hay seguimiento configurado, también se agrupa una única rama remota del mismo nombre cuando su punta coincide o es un ancestro de primer padre cargado. El fondo y la línea distinguen los commits alcanzables desde las referencias remotas cargadas de los demás commits locales. Esta indicación depende del historial y las referencias disponibles localmente tras el último fetch; si falta historia no se puede determinar toda la presencia remota. Un círculo adicional señala los commits con etiquetas Git; pasa el puntero para verlas y usa el menú contextual para hacer checkout. El nombre de cada rama visible permanece sobre su carril al desplazarse. En el historial compartido la prioridad se configura mediante patrones ordenados en **Ajustes → Prioridades globales de ramas**; por defecto tienen prioridad `main`/`master`, `develop`/`development` y `release/`. En **Configuración del repositorio → Prioridades de ramas del repositorio** puedes activar y guardar una lista propia que sustituye la global. El carácter `*` coincide con cualquier texto, incluida `/`; las ramas sin coincidencia quedan al final. La lista local se guarda en `ramal/branch-priorities.json` en el directorio Git común. Al seleccionar una rama en el panel izquierdo, la vista se desplaza a su punta si está cargada y visible. La rueda desplaza el gráfico horizontalmente; las flechas izquierda y derecha recorren commits de la rama y arriba y abajo siguen conexiones de merge y de primer padre entre ramas. En **Configuración del repositorio → Colores de autores del repositorio**, activa **Colorear commits por autor** y asigna colores a los autores cargados por correo electrónico (o por nombre si falta); se guardan en `ramal/author-colors.json` dentro del directorio Git común. Los autores sin color configurado usan el color del gráfico. Los cambios sin confirmar aparecen al final de la rama activa con una marca discontinua y permiten abrir el panel de cambios; Los commits se representan con dos círculos, con un centro adicional en los merges; su menú contextual ofrece las mismas acciones que el historial.
- En la vista de ramas, los stash con base cargada tienen carriles propios y menú contextual. Las conexiones muestran una flecha hacia el commit de destino. Las líneas discontinuas del color de acento conectan cherry-picks con su origen y las del color de error conectan reverts con el commit revertido, cuando sus mensajes contienen la referencia y ambos commits están cargados y visibles. Pasa el puntero sobre una conexión de merge, cherry-pick o revert para ver los commits relacionados; su menú contextual permite navegar al destino y a los padres u origen disponibles.
- **Referencias visuales de ramas:** las ramas creadas desde Ramal guardan su commit base y la hora local de creación; al abrir un repositorio también se conserva la primera punta observada y su fecha de commit para las ramas existentes. Estos datos se guardan en `.git/ramal/branch-history.json` (o en el directorio Git común de un worktree), no son referencias Git y no se sincronizan con push/fetch. Una fecha detectada no representa la fecha real de creación.
- **Mensajes de commit:** el panel de commit ofrece **Historial** con los mensajes escritos antes en ese repositorio, guardados localmente bajo `ramal/` en el directorio Git común y sin sincronizar. **Merge … con mensaje…** en el menú de una rama permite escribir el mensaje del merge y añadir los mensajes de los commits que trae la rama o del historial; crea un commit de merge aunque Git pudiera avanzar la rama, salvo que lo desactives.
- **Parches:** crea y aplica archivos `.patch` a partir de una selección de cambios, incluidos archivos binarios y no rastreados, sin modificar el índice durante la exportación o aplicación.
- **Git y SSH para Windows y WSL:** las carpetas de una distribución WSL usan automáticamente su Git y su configuración SSH. Cada repositorio puede elegir otro entorno, ejecutable Git o archivo de configuración SSH. Desde Ajustes también puedes gestionar claves y archivos SSH de los entornos disponibles.
- **Enlaces a tareas:** define plantillas de URL y navegadores, asígnalos por repositorio y abre desde una rama una tarea como `NPH-12536`.
- **Repositorios organizados:** asigna etiquetas a los repositorios recientes para agruparlos en la pantalla de inicio.

El menú contextual de un commit ofrece las ramas remotas visibles que apuntan a él para cambiarlas como ramas locales. Si ya existe una rama local del mismo nombre, se cambia a ella. Las ramas conectadas usan alturas distintas y puedes seleccionar una conexión y su commit de destino con un clic. Una línea doble con un rombo conecta las ramas que apuntan al mismo commit; al pasar el puntero por el rombo se muestran sus nombres. Los botones + y − ajustan el espaciado del gráfico de ramas; activa la mano para desplazarlo arrastrando el fondo. La casa marca el commit actual; el botón flotante con el mismo icono permite volver a él en el gráfico y en la vista de ramas, siempre que esté cargado. Cada worktree activo muestra una casita junto a su commit: la de la pestaña abierta aparece rellena y las demás contorneadas, con su nombre si hay hasta cuatro. Haz clic en una contorneada para abrirla en su propia pestaña.

### Limitaciones de la vista de ramas experimental

- La asignación de commits a carriles es una representación: Git no conserva una rama propietaria de cada commit. Se sigue el primer padre y se aplica la prioridad visual configurada; los orígenes deducidos pueden ser ambiguos.
- Solo se representan los commits cargados. Usa **Load older commits…** para ampliar el historial; la aplicación carga hasta 100 000 commits. Los padres u orígenes que no estén disponibles no pueden conectarse.
- La separación horizontal entre commits es uniforme: las fechas son las de autor y la distancia no representa el tiempo transcurrido. Las fechas pueden no seguir el orden del historial.
- Las referencias de origen y los colores se guardan localmente en el directorio Git común y no se sincronizan con `push` o `fetch`. Las fechas obtenidas al detectar ramas existentes son fechas de commits, no fechas de creación. Los cambios externos de nombre o las ramas eliminadas pueden dejar metadatos antiguos.
- Los merges fast-forward no crean un commit de merge y no tienen una conexión de merge propia. Los cherry-picks y reverts solo se conectan cuando el mensaje contiene la referencia original de Git y ambos commits están cargados y visibles; no se infieren relaciones a partir del contenido.

## Funciones

**Repositorios y pestañas**

- Página de inicio para comprobar la instalación de `git`, abrir, crear (`git init`) o clonar repositorios y acceder a los recientes.
- En **Nueva pestaña**, añade una o varias etiquetas a cada repositorio reciente para organizarlo en grupos; un repositorio con varias etiquetas aparece en cada grupo correspondiente. Haz clic derecho en la cabecera de una etiqueta y elige **Abrir todos los repositorios de esta etiqueta**, **Cerrar todos los repositorios de esta etiqueta** o configura su icono y color en **Apariencia de la etiqueta**. Si un repositorio tiene varias etiquetas con estilo, se usa la primera según el orden de sus etiquetas; sin etiquetas con estilo se muestra el estilo individual. El cierre respeta la protección del editor y omite los repositorios ocupados.
- Pestañas como las de un navegador, una por repositorio: Ctrl+T, Ctrl+W y clic central; Ctrl+Shift+T vuelve a abrir la última cerrada. Se recuerdan las pestañas abiertas, los repositorios recientes, el tema y los ajustes.
- Los cambios realizados desde el editor, la terminal u otros programas aparecen automáticamente gracias a la vigilancia de la carpeta.

**Gráfico**

- Todas las ramas, con carriles de colores y navegación con ↑/↓. El historial carga 1500 commits cada vez al desplazarse.
- En Ajustes → Apariencia → Filas de commits puedes activar **Colorear el fondo de las filas**. Está desactivado por defecto y utiliza colores distintos para facilitar el seguimiento de las filas del gráfico.
- Estilos de rama: añade reglas globales ordenadas en Ajustes y reglas del repositorio mediante el botón de la paleta de su barra de herramientas. Patrones como `main` o `feature/*` coinciden con nombres de ramas locales y remotas. Puedes elegir un color opcional, un multiplicador de anchura y una línea continua o uno de siete patrones discontinuos o punteados. Las reglas del repositorio se guardan en `ramal/branch-styles.json` dentro del directorio común de Git y prevalecen sobre las globales. En el historial compartido gana la primera regla que coincida; los estilos siguen el historial del primer padre de cada rama identificada. Las ramas eliminadas no se pueden identificar.
- Las etiquetas de ramas y tags aparecen en una columna a la izquierda del gráfico, solo en su último commit y unidas a él. Muestran texto blanco, un portátil para una rama local, una nube cuando existe una rama remota en ese commit (`x` y `origin/x` comparten etiqueta), un icono de pull request si hay una abierta y `+N` si coinciden más referencias. También se muestran el avatar del autor y la antigüedad del commit. Las columnas de autor, fecha y hash son opcionales. Arrastra los separadores de las cabeceras para cambiar su anchura; las columnas se ajustan sin superponerse. Haz doble clic en el separador del gráfico para ajustarlo a sus carriles. Si una etiqueta no cabe, su nombre completo aparece al pasar el puntero.
- La etiqueta de la rama activa tiene un color sólido; las demás son más oscuras. Haz doble clic en una etiqueta para cambiar a esa rama o tag. Pasa el puntero sobre `+N` para ver las referencias del commit y haz doble clic en la que quieras.
- Haz doble clic en una etiqueta situada más adelante que una rama, por ejemplo la remota, para mover allí la rama y activarla si hace falta. Los cambios sin confirmar se guardan temporalmente en un stash y se reaplican; si hay conflictos, quedan para resolver y se conserva el stash. Si las ramas han divergido, la barra ofrece rebase, merge o reset.
- Oculta o aísla ramas desde el panel izquierdo: el ojo que aparece al pasar el puntero oculta la rama y sus commits; *Solo* en su menú muestra únicamente las ramas aisladas. El filtro se aplica tanto al gráfico Git como a la vista de ramas; la rama activa permanece visible. Las cabeceras indican cuántas se muestran (`4/5`) y la barra permite recuperar todas. La elección se guarda por repositorio.
- Los stashes aparecen en el gráfico sobre el commit en el que se crearon, con su icono.
- Cada commit muestra su resumen y, atenuado y recortado al espacio disponible, el resto del mensaje. Si hay cambios sin confirmar, aparece una fila encima del historial.
- Busca con Ctrl+F en mensajes, autores y hashes de todo el historial, o cambia a *Código* para localizar commits que añadieron o eliminaron texto en un archivo (`git log -S`). Enter y Shift+Enter recorren los resultados y cargan historial anterior si es necesario.
- Haz clic derecho en un commit de la rama activa para editar su mensaje, moverlo o eliminarlo sin abrir el editor de rebase interactivo. Ctrl+Z deshace cada operación.
- El menú de un commit permite crear una rama o tag, hacer checkout, rebase interactivo, cherry-pick, revert o reset de la rama actual hasta ese commit (soft, mixed o hard, con confirmación); también ofrece los menús de sus ramas y permite copiar el hash, mensaje o nombre de rama. El menú de una etiqueta de rama ofrece checkout, fast-forward, merge, rebase y rebase interactivo sobre ella.
- Para aplicar un commit a la rama actual, elige *Hacer cherry-pick en la rama actual* en su menú. En el diálogo, *Incluir referencia al commit de origen* está marcado por defecto y añade al mensaje la referencia estándar de Git al commit original; desmárcalo para omitirla. Puedes seguir la referencia desde el detalle si el commit es accesible en el historial dentro del límite de carga. Si aparecen conflictos, resuélvelos y finaliza el cherry-pick desde el cuadro de commit o aborta la operación desde el aviso.
- Arrastra un commit sobre la punta visible de una rama local en el gráfico o la vista de ramas para elegir merge o cherry-pick. Si varias ramas comparten la punta, elige la de destino. Ramal requiere el árbol de trabajo limpio y cambia a esa rama si es necesario; si la operación falla, permanece en ella. *Preparar el merge sin confirmar* modifica el área de preparación y los archivos, pero deja la fusión pendiente para revisar los cambios, resolver conflictos y confirmar o abortar. En la vista de ramas desactiva la mano para arrastrar commits. El cherry-pick de commits de merge no está disponible en este diálogo.
- Comparación: Ctrl+clic en un segundo commit, o *Comparar con…* en su menú, muestra los archivos diferentes y permite abrir cada diff. La fila de cambios representa el árbol de trabajo. En una rama, *Cambios que x añade a main* muestra lo cambiado desde la divergencia, como una pull request; *Comparar main con x* muestra todas las diferencias. Una casilla alterna entre ambas vistas y el panel derecho indica cuántos commits exclusivos tiene cada lado.
- Rebase interactivo: los commits que se van a reescribir aparecen con el más reciente arriba. Se pueden mover y marcar como pick, reword —editando el mensaje—, squash, fixup o drop antes de iniciar el rebase. Ctrl+Z deshace los cambios.

**Ramas, remotos, worktrees, stashes y tags** (izquierda)

- Para eliminar un grupo completo, abre el menú contextual de su encabezado. La confirmación indica cuántas ramas se eliminarán. Las ramas abiertas en worktrees se omiten. La eliminación local comprueba si las ramas están fusionadas y ofrece una opción para forzarla. Las eliminaciones locales realizadas se pueden deshacer, incluso si alguna rama no pudo eliminarse. El menú de un grupo remoto permite eliminar sus ramas del servidor con confirmación.
- Al crear ramas, selecciona un nombre exacto o un prefijo configurado. Los nombres admiten letras y números ASCII y guiones, sin guion inicial. Configura las opciones globales en Ajustes o una lista propia en la configuración del repositorio. La lista local se guarda en `ramal/branch-names.json` dentro del directorio común de Git. La selección también se aplica al crear una rama en un worktree. Las ramas existentes conservan sus nombres.
- Ramas locales agrupadas por el primer componente de su nombre (como `feature/` o `release/`), con commits por delante y por detrás. Los grupos se pueden plegar; las ramas remotas se agrupan también dentro de cada remoto. Su menú permite hacer checkout —también en otro worktree—, fast-forward, merge o rebase sobre la rama actual, push, crear una pull request, renombrar o eliminar.
- Remotos: añadir, editar nombre y URL, hacer fetch de uno o eliminarlo; debajo aparecen sus ramas, plegadas por defecto para cada remoto. El menú de cada rama permite elegir el remoto de push. El botón Push conserva su comportamiento habitual y, si aún no hay upstream y existen varios remotos, permite elegirlo; su menú contextual también ofrece todos los destinos. Enviar a otro remoto conserva el upstream existente. La flecha junto a Push y el menú contextual de cada rama permiten forzar el envío a un remoto. La confirmación usa `--force-with-lease` por defecto y ofrece forzar sin protección con una advertencia.
- Worktrees: añadir uno con una rama existente o nueva, abrirlo en una pestaña o terminal, bloquearlo, eliminarlo o limpiar sus referencias.
- Stashes: guardar todos los archivos o una selección, con mensaje e incluidos los no rastreados; ver su contenido, incluidos los archivos no rastreados, aplicar, hacer pop o eliminar. Git incluye todos los archivos preparados en un stash parcial, por lo que la selección debe incluirlos; guardar un archivo renombrado requiere actualmente seleccionar todos los archivos.
- Pull requests de GitHub mediante `gh`, de Gitea mediante `gt` o merge requests de GitLab mediante `glab`: listarlas, abrirlas en el navegador, hacer checkout o crearlas desde una rama. Este flujo utiliza el remoto predeterminado (origin, o el primero si no existe origin); el listado y el detalle usan ese remoto. El botón **+** de pull requests permite crear una solicitud eligiendo remotos y ramas ya publicados de origen y destino, sin hacer push. Para forks se requiere el mismo servidor y nombre de repositorio.
- En GitHub y Gitea, el menú de una solicitud ofrece **Detalles de la pull request** con ramas, descripción y estado. Las pestañas **Archivos** y **Comentarios** muestran los archivos modificados y los comentarios generales y en línea y los resúmenes de revisión. Selecciona un archivo en **Archivos** para ver su diff. La consulta de diferencias se limita a 2 MiB. La consulta pagina automáticamente; GitHub limita la lista a 3000 archivos. Desde el detalle se puede aprobar una solicitud abierta, con comentario opcional y confirmación. También permite solicitar cambios o publicar un comentario general con confirmación. La solicitud de cambios deja abierta la PR. También se puede cerrar una solicitud abierta sin fusionarla o solicitar su fusión mediante merge, squash o rebase, tras confirmar. La fusión comprueba el commit de origen y no solicita borrar ramas. El forge puede ponerla en cola; comprueba el estado. La aprobación publica una revisión con la cuenta de la CLI y requiere permisos del forge. En Gitea puede publicar también comentarios de una revisión pendiente.
- Tags: crear ligeros o anotados, elegir el remoto al publicarlos y enviarlos o eliminarlos en cualquiera de los remotos desde su menú.

**Parches**

- Desde el menú de parches de la barra del repositorio puedes crear o aplicar un archivo `.patch`. Elige uno o varios archivos modificados: el parche recoge su contenido actual respecto a HEAD, incluidos archivos preparados, sin preparar, no rastreados, binarios y renombrados, sin modificar el índice. No se pueden exportar archivos con conflictos ni submódulos. Al aplicar un parche se comprueba primero y se deja el índice intacto; necesita una base compatible y, si hay conflictos, los comunica sin aplicar cambios parcialmente.

En **Ajustes → General → Importar, exportar y restablecer** puedes guardar o importar un JSON con las preferencias globales portables: apariencia, idioma, estilos y prioridades de ramas, enlaces a tareas y opciones de mensajes de commit, entre otras. No se incluyen rutas específicas del equipo, identidades Git ni ajustes de repositorios; las instrucciones de IA y las direcciones de tareas sí pueden estar presentes. La importación sustituye esas preferencias tras confirmarla. El reinicio global restaura los ajustes generales y conserva los ajustes de cada repositorio. En la configuración del repositorio puedes restablecer sus estilos, prioridades, colores de autores, selección de enlace a tareas y ajustes de Git/SSH, que vuelven a heredar los valores globales. Reinicia Ramal para aplicar cambios de Git/SSH.

La configuración del repositorio se muestra en el panel central y reúne, en bloques plegables, los ajustes de Git y SSH, los enlaces a tareas, los estilos de ramas y los colores de autores. Los ajustes generales también se organizan en bloques plegables.

En **Colores de autores del repositorio**, pulsa la muestra de un autor para elegir un color de la paleta de las pestañas o definir un color personalizado.

**Cambios y commits** (derecha)

- Listas de archivos con conflictos, sin preparar y preparados, con botones para preparar, retirar de preparación, descartar y marcar como resuelto, además de *Preparar todo* y *Retirar todo*. Selecciona varios archivos con sus casillas para prepararlos o sacarlos de preparación juntos; *Descartar todos* pide confirmación y elimina los cambios sin preparar y los archivos sin seguimiento. El selector permite ver los archivos como lista o árbol de carpetas. En el árbol, la casilla de una carpeta selecciona todos sus archivos y subcarpetas para prepararlos o sacarlos de preparación juntos. El menú de un archivo permite abrirlo, abrirlo en el editor, mostrar su carpeta, consultar su historial o blame e ignorarlo por archivo, extensión o carpeta mediante `.gitignore`; un archivo rastreado deja de estarlo.
- Prepara, retira o descarta un bloque del diff, o selecciona líneas concretas —Shift+clic para un rango— y aplica la acción solo a ellas. Los descartes se pueden deshacer con Ctrl+Z.
- Cuadro de commit con Ctrl+Enter —si no hay nada preparado, prepara todo—, opción de modificar el último commit con aviso si ya se publicó, identidad actual e identidades guardadas para cambiar la configuración del repositorio. En un repositorio de empresa, Ramal usa un correo permitido por la política sin cambiar la configuración de Git; si la identidad no encaja, pide confirmación antes de hacer el commit, y también antes de enviar commits con correo de empresa a un remoto que no es de empresa.
- Deshacer y rehacer con Ctrl+Z y Ctrl+Y para commits, enmiendas, merges, rebases, pulls, resets, cherry-picks, reverts, checkouts, creación, cambio de nombre o eliminación de ramas, tags y stashes.

**Mensajes de commit con IA**

En equipos de trabajo, el [modo empresa](docs/modo-empresa.md) permite importar un JSON con funciones permitidas, nombres de rama y proveedores de IA autorizados. El [generador HTML](docs/generador-empresa.html) crea este archivo. Puedes elegir Codex CLI, GitHub Copilot CLI u Ollama. Ramal comprueba los remotos y la identidad de Git y pide confirmación antes del envío.

- Activa la función en Ajustes → IA y elige Ollama, Codex CLI, GitHub Copilot CLI o Claude Code CLI. Para Ollama, configura la URL y un modelo instalado; la aplicación consulta los modelos del servidor configurado, o puedes introducir el nombre manualmente. Para Codex y Copilot, instala e inicia sesión en la CLI correspondiente. Pulsa **Actualizar modelos** para consultar los modelos disponibles desde la CLI de Codex o Copilot y elegir uno en el selector; si no había un modelo configurado, Ramal selecciona el predeterminado que devuelva la CLI. Si no se puede cargar la lista, puedes escribir el modelo manualmente. Selecciona idioma, formato, instrucciones y tiempo límite.
- Prepara primero los cambios y pulsa el icono de destellos junto a **Commit**. La IA genera el resumen y la descripción, que se cargan directamente en sus campos; si ya contienen texto, se solicita confirmación antes de sustituirlo. El diff preparado se envía al servidor elegido, que puede ser remoto. La generación no hace commit ni altera el índice. Si los cambios preparados cambian durante la generación, se rechaza el resultado.
- Antes de enviar se muestra el diff para IA y los binarios excluidos para confirmar el envío. Ramal omite las líneas de contexto vacías y los hashes de índice, conservando la sangría y las líneas modificadas. El límite de tamaño se configura en Ajustes → IA y vale 128 KiB por defecto. Se rechazan rutas con nombres que puedan indicar secretos o claves. Esta detección es limitada y no sustituye revisar el contenido antes de enviarlo. La cancelación descarta el resultado inmediatamente; una solicitud HTTP ya enviada puede seguir en el servidor hasta que termine o agote el tiempo límite.
- Claude Code se ejecuta con `claude --print`, sin herramientas, sin guardar sesión y en un directorio temporal vacío; recibe solo el diff preparado por stdin. Deja el modelo vacío para usar el predeterminado de Claude Code o indica un alias como `sonnet`.
- Codex y Copilot se ejecutan sin interacción en un directorio temporal vacío y reciben solo el diff preparado por stdin. Codex usa el sandbox de solo lectura, no carga su configuración de usuario y ejecuta la sesión de forma efímera. Copilot desactiva instrucciones personalizadas, extensiones y MCP integrado, y recibe una lista vacía de herramientas disponibles; su CLI guarda el historial local de la sesión en su directorio habitual de datos. Claude Code no está integrado. Consulta la [referencia de `codex exec`](https://developers.openai.com/codex/cli/reference), la [guía de Copilot CLI programático](https://docs.github.com/en/copilot/how-tos/copilot-cli/automate-copilot-cli/run-cli-programmatically) y la [documentación de los datos de sesión de Copilot](https://docs.github.com/en/copilot/concepts/security-governance-and-network-settings/session-data). La integración de Ollama usa `/api/tags` y `/api/generate`, sin streaming ni solicitud de razonamiento.
- Codex proporciona los modelos disponibles para la cuenta mediante su app-server y Copilot mediante una sesión ACP sin enviar instrucciones. Consulta la [documentación del selector de modelos de Codex](https://learn.chatgpt.com/docs/app-server#models).

**Diffs y conflictos** (centro)

- Vista unificada o lado a lado, colores de sintaxis para los lenguajes de bat —TypeScript, Vue, TOML, Dockerfile y otros—, resaltado de la parte modificada de cada línea, cambios de espacios opcionales y comparación de imágenes antes y después. Esc cierra la vista.
- Muestra solo los cambios o el archivo completo, en vista unificada o lado a lado; la aplicación recuerda ambas opciones. Una banda junto a la barra de desplazamiento señala los cambios: haz clic en ella o usa Alt+↑ y Alt+↓ para recorrerlos. Arrastra sobre las líneas para seleccionar texto y cópialo con Ctrl+C o clic derecho.
- Los archivos de un commit se muestran como lista de rutas o árbol de carpetas, mediante el selector situado encima.
- Al consultar los archivos de un commit, puedes filtrar por nombre de archivo sin distinguir mayúsculas de minúsculas. En *Todos los archivos*, haz clic en un archivo para ver sus diferencias en ese commit o usa el menú contextual para editar su versión actual del árbol de trabajo; al guardar, Git muestra los cambios sin preparar. Si el archivo histórico ya no existe en el árbol de trabajo, el editor informa del error. El historial de un archivo sigue sus cambios de nombre.
- En una comparación, el botón de restauración permite llevar al árbol de trabajo el archivo de la revisión izquierda o derecha, previa confirmación. También se pueden aplicar bloques o líneas seleccionadas del lado elegido: Git rechaza el parche si el contenido actual no coincide. Los cambios preparados permanecen en el índice; la aplicación de bloques o líneas se puede deshacer. Los diffs binarios, archivos nuevos, eliminados, renombrados y comparaciones que ignoran espacios solo admiten restauración del archivo completo.
- Colores de código: cuatro estilos propios de Ramal, procedentes de CodeCraft, o un tema instalado en VS Code, Insiders o VSCodium, importado desde Ajustes → Apariencia → Temas. El tema importado también colorea la ventana.
- Elige **Editar en Ramal** en el menú contextual de un archivo del árbol de trabajo o de su diff. Puedes editar texto, buscar la siguiente coincidencia y reemplazar una o todas las coincidencias del archivo. Guarda con **Guardar** o Ctrl+S (Cmd+S en macOS). El editor usa el tema de código configurado y admite Ctrl+F para buscar, Ctrl+H para ir al reemplazo, F3 para la siguiente coincidencia y Mayús+F3 para la anterior (Cmd en macOS).
- Abre **Buscar en archivos** en el panel central desde la barra o con Ctrl+Mayús+F (Cmd+Mayús+F en macOS). Usa Ctrl+F para ir al texto, Ctrl+H al reemplazo, Ctrl+L al filtro de rutas, Ctrl+Intro para buscar y Esc para cerrar (Cmd en macOS). Busca texto literal distinguiendo mayúsculas y minúsculas en archivos rastreados y en archivos nuevos no ignorados. El filtro acepta una parte de la ruta sin distinguir mayúsculas. Usa solo el filtro para localizar un archivo por su ruta.
- Abre un resultado para editarlo o confirma **Reemplazar en archivos** para guardar los reemplazos en los archivos encontrados. La búsqueda muestra hasta 500 resultados y debe acotarse si se supera ese límite para reemplazar en varios archivos. Ramal admite texto UTF-8 de hasta 2 MiB y comprueba si el archivo ha cambiado en disco antes de guardarlo. Los archivos editados se conservan en el árbol de trabajo para revisarlos y prepararlos.
- Haz doble clic o clic derecho en una línea del diff para abrir el archivo en esa línea en el editor.
- Los ajustes se agrupan en pestañas: General, Apariencia, Ramas, Git, Herramientas, IA y Seguridad. En **Ajustes → Herramientas** se elige el editor predeterminado y la lista que ofrece **Abrir con…** (de inicio, VS Code, Cursor, Zed, Sublime Text y Notepad++). Dentro de WSL puedes lanzar programas de Windows. *Aplicaciones por tipo de archivo* abre un tipo (por extensión o MIME, como `docx` o `application/pdf`) con el programa que elijas; los demás usan la aplicación predeterminada del sistema. En el editor de conflictos, *Mergeador externo* ejecuta `git mergetool` en su propia ventana.
- Los conflictos se abren en un editor de tres paneles: ambos lados con botones *Nuestro*, *Suyo* y *Ambos*, y debajo el resultado editable. También se puede elegir un lado para todo el archivo.
- Un merge, rebase, cherry-pick o revert detenido por conflictos muestra un aviso con la opción de abortar. El cuadro de commit permite finalizar la operación o continuar el rebase.
- Historial de archivo con todos los commits que lo modificaron, incluidos renombres; selecciona uno para ver su diff. La vista blame muestra quién modificó cada línea por última vez, destaca los cambios más recientes y permite ir al commit.
- Desde el diff abierto a partir del historial de un archivo, usa las flechas de la cabecera para navegar al commit anterior o siguiente que modificó ese archivo, sin volver a la lista. El contador indica la posición en su historial.
- La vista de diferencias también se puede abrir en una ventana externa, con el historial del archivo, la comparación y el detalle del commit en paneles independientes. Puedes abrir varias comparaciones independientes y mantenerlas abiertas al cambiar o cerrar pestañas. Selecciona un commit del historial para ver sus cambios.

**Barra de herramientas, terminal y aplicación**

- Deshacer, rehacer, fetch, pull y push con el número de commits entrantes y salientes; crear rama, stash, terminal, búsqueda, abrir la carpeta en el explorador o editor y actualizar con F5.
- Fetch en segundo plano cada pocos minutos, configurable en Ajustes; 0 lo desactiva. Solo la pestaña visible hace este fetch periódico: las demás esperan a tomar el foco y entonces hacen fetch si su último fetch es más antiguo que el intervalo. Al abrir un grupo de repositorios, cada uno hace un fetch de forma escalonada. Los worktrees de un mismo repositorio comparten la hora del último fetch.
- Autenticación HTTPS: si un remoto solicita usuario y contraseña o token y ningún gestor de credenciales los proporciona, aparece un diálogo y se repite la operación. Se conservan en memoria para esa pestaña; el gestor de credenciales de Git puede guardarlos. La clonación funciona igual.
- El botón **Registro Git**, junto a la terminal, muestra los comandos ejecutados por Ramal durante la sesión, incluidos los de todos los repositorios. El panel es un ajuste de toda la aplicación: si lo abres en un repositorio, sigue abierto al cambiar de pestaña y tras reiniciar Ramal, hasta que lo cierres. El filtro muestra por defecto acciones habituales como checkout, commit, merge, reset, revert, preparación de archivos y sincronización; también permite incluir consultas o todos los comandos internos, incluida la configuración de Git. El historial es temporal, conserva hasta 2000 entradas por nivel y puede limpiarse. Se ocultan las credenciales de las URL y los valores de configuración; no muestra comandos escritos en la terminal ni los procesos internos de Git y sus hooks.
- Panel de terminal con pestañas: PowerShell, cmd, Git Bash y WSL en Windows, y las shells disponibles en otros sistemas. Utiliza una pseudoterminal real —ConPTY en Windows— con colores, historial de desplazamiento, selección con el ratón y copia con Ctrl+C si hay selección, Ctrl+Shift+C o clic derecho.
- Paleta de comandos con Ctrl+P para buscar acciones y ramas por coincidencia aproximada.
- Navega por los archivos modificados con Alt+1 y ↑/↓; Alt+2 pasa al diff, donde ↑/↓ desplazan el contenido; Tab alterna entre paneles. Ctrl+Shift+H abre el historial y Ctrl+Shift+B, blame; usa Cmd en macOS.
- Ctrl+Mayús+N abre la creación de una rama desde el commit seleccionado; si está seleccionada la fila de cambios o no hay selección, utiliza HEAD. Ctrl+Mayús+C copia el nombre de la última rama seleccionada en la barra lateral o el hash del commit seleccionado en el gráfico. Los atajos de un menú contextual actúan sobre el elemento cuyo menú está abierto. Usa Cmd en macOS.
- Manual con F1 o el libro de la barra de título, con una explicación de cada parte y todos los atajos.
- En el manual, la pestaña **Situaciones comunes** ofrece guías paso a paso para resets, conflictos de pull requests y otras operaciones. También se abre desde la paleta de comandos.
- Cada guía incluye un diagrama y casillas de progreso guardadas. Puedes abrirla en una ventana independiente mientras trabajas.
- Avatares: cuentas de GitHub para repositorios de GitHub —mediante `gh` si está instalado o la API en otro caso—, API de avatares del servidor GitLab o Gravatar mediante un hash del correo. Se guardan en caché y pueden desactivarse.
- Ajustes de idioma —inglés o español de España—, zoom, anchura de la columna de ramas, columnas y fondos del gráfico, avatares, notificaciones, actualizaciones, temas de código, fetch en segundo plano, comando del editor, shell predeterminada, tamaño de fuente de la terminal e identidades guardadas.
- En **Configuración → Interfaz → Zoom por resolución**, pulsa **Añadir resolución actual**, ajusta el porcentaje y pulsa **Aplicar**. Mueve Ramal a otra pantalla para añadir su resolución. El porcentaje se aplica automáticamente al cambiar de monitor y se multiplica por la escala del sistema. Las pantallas sin perfil usan el **Zoom predeterminado**. En WSL, la detección depende de los monitores que exponga WSLg o el servidor gráfico utilizado.
- Enlaces a tareas: añade en Ajustes plantillas de URL con nombre, por ejemplo `https://empresa.atlassian.net/browse/{task}`, y elige un navegador para cada una. Marca **Predeterminada para los repositorios** en una plantilla para que se aplique a los repositorios que hereden la predeterminada, también si ya están abiertos. En **Configuración del repositorio → Enlaces a tareas del repositorio**, elige **Usar predeterminada**, una plantilla concreta o **Ninguna** y pulsa **Guardar plantilla de tareas del repositorio**. Las selecciones particulares existentes se conservan; una plantilla eliminada debe sustituirse manualmente. El menú de una rama extrae una clave en mayúsculas de estilo Jira, como `NPH-12536`, y la abre con el navegador configurado u otro elegido en el menú. Un navegador personalizado debe ser el nombre o la ruta de un ejecutable.
- En **Ajustes → Git**, edita la configuración global de Git del sistema local en el editor integrado. Se usa `GIT_CONFIG_GLOBAL` si está definido; si no, `~/.gitconfig` o la configuración XDG cuando corresponde. Git valida la sintaxis antes de guardar y Ramal rechaza la escritura si el archivo ha cambiado desde su apertura. Los archivos incluidos y la configuración Git de WSL no se editan aquí.
- Al abrir, crear o clonar un repositorio, el selector de carpetas recuerda la última ubicación utilizada si sigue disponible, también con la integración de escritorio de WSL.
- Gestión SSH en **Ajustes → Git → Gestión de SSH**: listar y copiar claves públicas, crear de forma interactiva una clave RSA de 4096 bits con `ssh-keygen` y editar la configuración SSH del entorno elegido. En Windows se pueden localizar distribuciones WSL para gestionar sus directorios SSH de Linux. La creación solicita la frase de protección en la terminal integrada y rechaza nombres de archivo existentes. Antes de guardar la configuración se comprueba si ha cambiado en disco. Las carpetas de Windows usan Git local y las de WSL usan automáticamente el Git y la configuración SSH de su distribución. En la configuración de cada repositorio, **Git / SSH** permite elegir otro entorno, ejecutable Git o archivo de configuración SSH; reinicia para aplicar los cambios. Antes de operaciones remotas, desbloquea las claves protegidas en un agente SSH disponible para los procesos de WSL.
- En macOS y Linux, las preguntas de SSH —contraseña, frase de protección o confianza en un host nuevo— aparecen en un diálogo: Ramal actúa como `SSH_ASKPASS`.
- Consulta GitHub cada 12 horas para detectar nuevas versiones y muestra un aviso para descargarlas; se puede desactivar.
- Avisos en pantalla y notificación de escritorio cuando termina una operación larga con la ventana en segundo plano.
- Temas oscuro, gris medio y claro, basados en las paletas Pro de PhotoCraft.

## Descarga

Los paquetes para Windows, Debian y RPM se publican en la [página de versiones](https://github.com/jmmanzano/ramal/releases). Es necesario tener Git instalado. Para instalar un paquete Debian descargado:

```bash
sudo apt install ./ramal-linux-amd64.deb
```

En una distribución que use RPM, instala `ramal-linux-x86_64.rpm` con `sudo dnf install ./ramal-linux-x86_64.rpm`. La generación de AppImage está pendiente en el flujo actual.

En WSLg, Ramal usa XWayland para que el doble clic en la barra de título maximice o restaure la ventana y Windows pueda mostrar su icono en la barra de tareas. Para abrirlo con Wayland, ejecuta `RAMAL_WSLG_WAYLAND=1 ramal` desde la distribución.

El flujo de GitHub genera el ejecutable y el instalador de Windows, además de paquetes Debian y RPM. Una etiqueta de versión formada por `v` y la versión de `Cargo.toml` publica una release; una ejecución manual solo genera artefactos descargables.

## Compilación y ejecución

```bash
cargo run --release                   # iniciar
cargo run --release -- path/to/repo   # abrir directamente un repositorio
cargo test
```

Linux necesita los paquetes de sistema habituales de eframe, por ejemplo `libxkbcommon-dev`, `libgtk-3-dev` para los diálogos de archivos y `libdbus-1-dev` para las notificaciones. Para las pull requests se necesita la CLI de GitHub (`gh`), GitLab (`glab`) o Gitea (`gt`) con una sesión iniciada. `gt` requiere Gitea 28 o posterior. Para servidores Gitea con dominio propio, inicia sesión con `gt auth login`: Ramal identifica el servidor por las cuentas configuradas en `gt`. En Ajustes → Configuración de CLI de forges hay un asistente para comprobar las herramientas, abrir sus instrucciones oficiales y copiar los comandos de instalación e inicio de sesión. Ejecuta los comandos en una terminal del mismo entorno que Ramal; si instalas una CLI y no se detecta, reinicia la aplicación.

Al ejecutar la aplicación Linux dentro de WSL, activa **Ajustes → General → WSL → Usar integración de escritorio Linux en WSL** si el selector de carpetas o los enlaces no utilizan el escritorio Linux. Esta opción usa `zenity` para seleccionar carpetas y `xdg-open` para abrir enlaces; instálalos dentro de la distribución Linux y configura su navegador predeterminado. Está desactivada por defecto. Si la asociación del navegador Linux apunta a un lanzador de Windows como `wslview`, cambia también el navegador predeterminado de Linux.

### Examinar la interfaz sin ventana

`examples/ui_shot.rs` controla la aplicación sin abrir una ventana mediante egui_kittest y guarda imágenes PNG:

```bash
cargo run --example ui_shot -- path/to/repo /tmp/shot click:500,266 shot key:Escape shot
```

Pasos disponibles: `click:x,y`, `dclick:x,y`, `rclick:x,y`, `cclick:x,y` —con Ctrl/Cmd—, `sclick:x,y` —con Shift—, `drag:x1,y1,x2,y2`, `hover:x,y`, `wheel:x,y,dy` —un valor negativo desplaza hacia abajo—, `leave`, `open:path` —otro repositorio en una pestaña nueva—, `key:Name`, `ckey:Name` —con Ctrl/Cmd—, `type:text`, `wait:ms` y `shot`. Las capturas del README se crearon así, con el tema claro y un repositorio de demostración.

## Estructura

| Archivo | Función |
| --- | --- |
| `src/git.rs` | Adaptador de la CLI de `git` y análisis de referencias, historial, estado, stashes, remotos y búsquedas. |
| `src/branch_styles.rs` | Reglas de color, grosor y patrones de línea para las ramas del gráfico. |
| `src/graph.rs` | Disposición de los carriles del gráfico de commits. |
| `src/forge.rs` | Pull y merge requests mediante `gh`, `glab` y `gt`. |
| `src/avatars.rs` | Avatares de GitHub, GitLab o Gravatar, con caché en disco. |
| `src/update.rs` | Comprobación de nuevas versiones. |
| `src/desktop_entry.rs` | Entrada del menú de aplicaciones para el AppImage. |
| `src/shell_path.rs` | En macOS, PATH de la shell de inicio para los comandos que ejecuta Ramal. |
| `src/settings.rs` | Ajustes del usuario y su formulario. |
| `src/i18n.rs` y `src/i18n/es-ES.tsv` | Selección de idioma y catálogo de traducciones al español. |
| `src/ssh_manager.rs` | Gestión de claves y configuración SSH local o de WSL. |
| `src/task_links.rs` | Plantillas de enlaces a tareas y selección de navegador. |
| `src/manual.rs` | Manual de funciones y atajos de teclado, accesible con F1. |
| `src/theme.rs` | Colores, fuentes y estilo de egui basados en los temas Pro de PhotoCraft. |
| `src/icons.rs` | Iconos SVG de Lucide integrados y coloreados. |
| `src/terminal.rs` | Terminal integrada: pty, interpretación VT (`vt100`), dibujo, teclas y selección. |
| `src/repo/mod.rs` | Pestaña del repositorio: estado, operaciones Git en segundo plano, deshacer/rehacer y barra de herramientas. |
| `src/repo/sidebar.rs` | Ramas, remotos, worktrees, stashes, pull requests y tags. |
| `src/repo/branch_filter.rs` | Ramas ocultas o aisladas en el gráfico. |
| `src/repo/columns.rs` | Anchura y ajuste de las columnas del gráfico al arrastrar sus separadores. |
| `src/repo/graph_view.rs` | Gráfico de commits, etiquetas, búsqueda y menú de commits. |
| `src/repo/detail.rs` | Detalle de commits y stashes, cambios y cuadro de commit. |
| `src/repo/diff.rs` | Carga y visualización de diffs unificados, divididos y de imágenes. |
| `src/repo/patch.rs` | Acciones de creación y aplicación de parches. |
| `src/repo/highlight.rs` | Colores de sintaxis con syntect y las sintaxis de bat mediante `two-face`. |
| `src/vscode/` | Búsqueda y lectura de temas de VS Code para el código y la ventana. |
| `src/code_theme.rs` | Estilos de código de Ramal y tema activo. |
| `src/askpass.rs` | Preguntas de SSH mostradas en la ventana mediante `SSH_ASKPASS`. |
| `src/repo/conflict.rs` | Editor de conflictos de tres paneles. |
| `src/repo/rebase.rs` | Editor de rebase interactivo y lista de operaciones. |
| `src/repo/file_view.rs` | Historial y blame de un archivo. |
| `src/repo/dialogs.rs` | Diálogos de ramas, tags, stashes, remotos, worktrees, pull requests y confirmación. |
| `src/repo/widgets.rs` | Componentes gráficos compartidos: cabeceras, filas de archivos, avatares y pestañas. |
| `src/app.rs` | Ventana principal, pestañas, inicio, clonación, paleta, ajustes y avisos. |

Recursos y sus licencias: [ATTRIBUTION.md](ATTRIBUTION.md).

## Licencia

MIT o Apache-2.0, a tu elección ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).
