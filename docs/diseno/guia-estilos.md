# Guía de estilos de Ramal

Esta guía complementa `src/theme.rs`, `src/icons.rs` y `src/repo/widgets.rs`. Los componentes deben comprobarse visualmente en los temas disponibles.

## Color y contraste

Usar los roles de `Tokens` para superficies, texto, separación, foco y estados. `dock` es la superficie de panel, `card` la de diálogo, `text` el texto principal, `text_dim` el secundario y `accent` la selección. Los roles `success`, `warning` y `danger` expresan resultados y acciones Git. El color no debe ser la única indicación de un estado Git.

Los carriles del gráfico identifican ramas y deben contrastar con el fondo efectivo `dock`, incluida la selección y los temas importados. El objetivo mínimo es 3:1 para líneas y símbolos necesarios para interpretar el gráfico. Comprobar el azul y el violeta en fondos oscuros y sobre filas seleccionadas, manteniendo diferenciación entre carriles. Conservar las preferencias explícitas de color del usuario. Para estilos personalizados con contraste insuficiente, ofrecer un indicador adicional o avisar sin sobrescribir su elección. Las líneas de merge conservan su verde semántico y las relaciones usan sus patrones y flechas propios.

## Tipografía y disposición

Usar las fuentes y tamaños de `src/theme.rs`. Inter se usa para la interfaz y JetBrains Mono para hashes, código y diffs. El texto secundario debe ser legible en ambos idiomas. Las rutas y nombres largos se recortan sin invadir controles, con el valor completo disponible al pasar el puntero. Los paneles y diálogos deben seguir siendo utilizables con zoom y ventanas estrechas. El contenido extenso desplaza dentro de un área limitada.

Usar la densidad y espaciado comunes de `src/repo/widgets.rs`. Las acciones de una misma barra deben tener dimensiones y alineación coherentes. Evitar que el desplazamiento o la selección de una vista cambien inesperadamente las dimensiones del diálogo.

## Iconos y controles

`src/icons.rs` concentra los iconos y botones comunes. Utilizar solo icono para acciones frecuentes cuya forma tenga significado reconocido y cuyo contexto sea claro. Cada control necesita nombre accesible traducido, ayuda al pasar el puntero, foco visible, estado deshabilitado comprensible y área de interacción suficiente. El estado seleccionado debe verse independientemente del color. Mantener texto para operaciones destructivas, confirmaciones, acciones Git ambiguas y pestañas cuyo significado no sea inequívoco.

Para presentación de diff, reutilizar `columns-2` para «Lado a lado» y `rows-2` para «Unificado», como en `src/repo/diff.rs`. La vista previa del envío a IA y cualquier diff de PR que permita cambiar disposición deben usar los mismos símbolos, orden, traducciones y señal de selección. Un botón de disposición no debe simular un modo que la vista no admite. La selección por teclado y la descripción accesible deben coincidir con la disposición visible.

Las pestañas «Descripción», «Archivos» y «Comentarios» de PR conservan su texto para facilitar el reconocimiento. Los botones de aprobar, solicitar cambios, comentar, cerrar y fusionar conservan texto porque sus consecuencias difieren.

## Estados y acciones Git

Cada control admite reposo, hover, foco, pulsado y deshabilitado. Los indicadores de carga, error y vacío deben distinguirse del contenido. Las confirmaciones destructivas muestran qué referencias o archivos se afectan, consecuencias, opción de cancelar y recuperación disponible. La protección de ramas abiertas en worktrees debe comunicarse. Las acciones de ramas remotas indican el remoto afectado y su efecto compartido.

## Revisión pendiente

La guía se basa en inspección del código. Queda por comprobar visualmente en ventanas estrechas, escalas de zoom, temas claros, oscuros e importados, y mediante navegación con teclado. También deben medirse los contrastes reales de los carriles sobre todas las superficies que puedan aparecer detrás de ellos.
