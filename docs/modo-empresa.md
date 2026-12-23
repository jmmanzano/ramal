# Modo empresa de Ramal

La política del equipo asigna cada repositorio autorizado a una empresa y a su proveedor de IA. Ramal comprueba las direcciones efectivas de lectura y escritura de todos los remotos, además de los correos efectivos de autor y confirmador. Estos correos identifican a la persona a efectos de Git. La autenticación de IA corresponde al proveedor elegido.

## Importación de la política

El [generador de configuración empresarial](generador-empresa.html) crea el archivo `enterprise.json` desde el navegador. Elige las capacidades, el esquema de ramas y las empresas que utilizarán su IA.

1. Abre Ramal y entra en **Configuración → Seguridad empresarial**.
2. Pulsa **Importar JSON de empresa…**, selecciona el archivo y reinicia Ramal.
3. Comprueba los permisos y las reglas de rama que se muestran en la configuración. Puedes actualizar o retirar la copia importada desde la misma sección.

Se guarda una copia en el directorio de datos de Ramal de la persona. La instalación administrativa sigue disponible como opción.

| Aplicación | Ubicación de política administrativa |
|---|---|
| Ramal nativo de Windows, también con Git de WSL | `C:\ProgramData\Ramal\enterprise.json` |
| Ramal de Linux o macOS | `/etc/ramal/enterprise.json` |
| Ramal de Linux ejecutado en WSLg | `/etc/ramal/enterprise.json` de la distribución |

Una política administrativa tiene prioridad sobre la importada. En Unix debe ser propiedad de root y sin escritura de grupo u otros. La política importada puede sustituirse por la persona que la instaló. El archivo debe ser JSON válido de hasta 64 KiB. La política inválida bloquea la IA y las capacidades externas gestionadas.

## Permisos y nombres de rama

Todos los campos del objeto `permissions` son booleanos. El generador permite activarlos y desactivarlos individualmente.

| Campo | Función |
|---|---|
| `avatars` | Consulta de avatares externos |
| `updates` | Comprobación de actualizaciones |
| `background_fetch` | Fetch periódico |
| `pull_requests` | Consulta y operaciones de PR/MR mediante CLI |
| `clone_credentials` | Introducción de credenciales en el diálogo de clonación |
| `personal_ai` | IA del proveedor personal configurado para commits y PR permitidas |
| `enterprise_ai` | IA de commit de empresas autorizadas cuando la IA personal está desactivada |

Los permisos concedidos siguen respetando las preferencias individuales, como la frecuencia de fetch y la activación de avatares. Una política antigua sin `permissions` conserva su comportamiento restrictivo previo. El generador nuevo habilita las capacidades ordinarias de Git y deja la IA personal desactivada por defecto. Si se desactivan ambas opciones de IA, la generación queda bloqueada.

El campo opcional `branch_names` contiene los nombres exactos y prefijos corporativos. Tiene prioridad sobre las listas globales y de repositorio al crear una rama o un worktree con rama nueva. Un valor omitido o `null` permite usar las preferencias normales. Una lista vacía impide crear ramas en esos diálogos. Solo son válidos los caracteres ASCII alfanuméricos, el guion y una barra final en los prefijos.

Ejemplo con dos empresas. Sustituye los nombres, correos, direcciones y modelos por los aprovisionados por TI.

```json
{
  "version": 1,
  "permissions": {
    "avatars": true,
    "updates": true,
    "background_fetch": true,
    "pull_requests": true,
    "clone_credentials": true,
    "personal_ai": false,
    "enterprise_ai": true
  },
  "branch_names": ["main", "develop", "feature/", "fix/", "hotfix/", "release/", "chore/", "docs/"],
  "companies": [
    {
      "id": "empresa-a",
      "name": "Empresa A",
      "git_emails": ["persona@empresa-a.example"],
      "repositories": [
        "https://git.empresa-a.example/plataforma/*",
        "ssh://git@git.empresa-a.example/plataforma/*"
      ],
      "provider": "copilot"
    },
    {
      "id": "empresa-b",
      "name": "Empresa B",
      "git_emails": ["persona@empresa-b.example"],
      "repositories": ["https://github.com/empresa-b/proyecto.git"],
      "provider": "ollama",
      "url": "http://127.0.0.1:11434",
      "model": "mensajes-empresa-b"
    }
  ]
}
```

- Las reglas de repositorio admiten una URL HTTPS o SSH exacta, o un prefijo de ruta acabado en `/*`. El esquema, servidor, puerto y, para SSH, usuario deben corresponder. Ramal admite también el formato SSH de Git `git@servidor:grupo/repositorio.git` y compara la ruta con o sin el sufijo `.git`. Usa nombres de servidor DNS y configura explícitamente ambos protocolos si se utilizan.
- Un repositorio sin remoto, con un remoto fuera de lista o con reglas que coinciden con más de una empresa queda bloqueado. Git aplica sus reescrituras de URL antes de la comprobación. Para SSH, administra también los alias y la configuración del cliente.
- Reinicia Ramal tras instalar o retirar la política. **Configuración → Seguridad empresarial** muestra el estado y las empresas configuradas. Ramal relee la política antes de enviar y pide una nueva revisión si cambia el destino. Los ajustes del repositorio y las importaciones personales no pueden añadir destinos a la política.
- Los permisos de la política controlan las funciones de Ramal. Las operaciones Git iniciadas por la persona y la terminal integrada conservan sus permisos de red.

## Proveedores de IA

| `provider` | Campos de configuración | Sesión o destino |
|---|---|---|
| `codex` | `model` opcional. Si se omite, Ramal consulta el modelo predeterminado de la CLI. | Codex CLI instalado y autenticado en el entorno donde se ejecuta Ramal. |
| `copilot` | `model` opcional. Si se omite, Copilot aplica su selección predeterminada. | GitHub Copilot CLI instalado y autenticado en el entorno donde se ejecuta Ramal. |
| `ollama` | `model` obligatorio. `url` es la dirección base y, si se omite, vale `http://127.0.0.1:11434`. | Conexión directa al servidor, sin token de pasarela. Se admite HTTPS o HTTP en loopback. `localhost` se resuelve directamente a `127.0.0.1` para HTTP. |
| `gateway` | `gateway` es el endpoint HTTPS completo y `model` es obligatorio. | Pasarela opcional con token por empresa. Las políticas anteriores con `gateway` y sin `provider` siguen funcionando. |

Con Codex y Copilot, inicia sesión con la cuenta de trabajo. Ramal muestra qué CLI se usará, pero el correo de los commits no verifica la cuenta que tiene abierta la CLI. La política del proveedor y del equipo debe gestionar esa cuenta y sus permisos. Al usar la IA de empresa, Ramal no muestra la salida de diagnóstico de la CLI ni crea los archivos de traza de Codex. La CLI y sus servicios pueden conservar su propio historial según su configuración.

Para Codex, usa el identificador del modelo, por ejemplo `gpt-6-luna`. Ramal convierte también `GPT-6-Luna` a ese identificador y lo muestra en la revisión antes del envío. Comprueba los modelos disponibles para la cuenta en el selector de Codex. Si omites `model`, Ramal consulta el modelo predeterminado. Los errores de empresa muestran indicaciones sobre modelo, sesión, conexión o versión cuando puede identificarlos, sin mostrar la salida de la CLI que podría contener el diff.

Si ejecutas Ramal de Windows con Git de WSL como backend, la IA usa las CLI instaladas en Windows. Si ejecutas Ramal de Linux en WSLg, usa las CLI de esa distribución. La dirección loopback de Ollama se interpreta desde el entorno donde se ejecuta Ramal.

En **Commit**, el botón de IA abre una vista previa del diff con la empresa, el proveedor y, cuando se conoce, la URL y el modelo. Justo antes de enviar, Ramal vuelve a verificar el diff preparado y la política. Si cambian las condiciones, pide revisarlos de nuevo.

## Pasarela opcional

Si eliges `gateway`, Ramal envía una petición `POST` al endpoint HTTPS exacto de la política, con el formato no streaming de Ollama y un encabezado `Authorization: Bearer`. Espera una respuesta JSON con el campo `response`, que contiene un mensaje de commit convencional. Tanto para Ollama directo como para la pasarela, Ramal rechaza redirecciones y no hereda un proxy de entorno.

El inicio de sesión corporativo se realiza fuera de Ramal. El gestor de sesión de la empresa debe emitir y renovar un token de corta duración válido solo para su pasarela y guardarlo como `<id>.token` en el directorio de sesión de la persona:

| Aplicación | Directorio de sesión |
|---|---|
| Windows | `%LOCALAPPDATA%\Ramal\enterprise-session` |
| Linux o WSLg | `$XDG_DATA_HOME/ramal/enterprise-session` o `~/.local/share/ramal/enterprise-session` |
| macOS | `~/Library/Application Support/ramal/enterprise-session` |

El archivo debe contener solo el token. Usa modo `0600` y un directorio privado en Unix, o una ACL exclusiva del usuario en Windows. No guardes estos archivos en un repositorio ni en una carpeta compartida. Ramal no exporta el token ni lo pasa a procesos Git o a una CLI de IA. La pasarela comprueba la identidad, los permisos, el destino del modelo y la caducidad antes de procesar. Si la empresa registra el uso, configura la pasarela para registrar metadatos de autorización y excluir el diff, los tokens y las respuestas.

Los controles de Ramal reducen errores de encaminamiento y envíos involuntarios. La restricción de salida debe aplicarse también en Windows y en los entornos Linux o WSL permitidos, incluyendo los procesos hijos. Antes de autorizar repositorios reales, prueba con datos ficticios que el equipo solo puede llegar a los destinos aprobados y que las sesiones se revocan correctamente.

## Verificar la cuenta de IA

Para Codex puedes añadir a cada empresa una lista opcional de correos de IA:

```json
"provider": "codex",
"model": "gpt-6-luna",
"ai_emails": ["persona@empresa.example"]
```

Antes de generar, Ramal consulta `account/read` del servidor local de Codex y compara el correo con la lista. Si no puede obtenerlo o no coincide, detiene el envío. Una cuenta autenticada mediante clave API puede no proporcionar correo. Sin `ai_emails` no se verifica la cuenta de IA. Los correos Git se siguen comprobando por separado.

Esta verificación se admite actualmente para Codex. Copilot, Ollama y la pasarela no admiten esta lista. La identidad se consulta en un proceso separado del envío. Para garantías corporativas frente a cambios de sesión o manipulación local, aplica también controles en el proveedor o la pasarela.

Ramal no impone un límite de tamaño al diff del commit. Si el proveedor rechaza la entrada por su ventana de contexto, se muestra un error. Se mantienen las comprobaciones de secretos y archivos binarios.
