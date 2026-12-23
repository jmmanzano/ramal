# Modo empresa de Ramal

La política del equipo asigna cada repositorio autorizado a una empresa y a su proveedor de IA. Ramal comprueba las direcciones efectivas de lectura y escritura de todos los remotos, además de los correos efectivos de autor y confirmador. Estos correos identifican a la persona a efectos de Git. La autenticación de IA corresponde al proveedor elegido.

## Importación de la política

El [generador empresarial](generador-empresa.html) crea archivos RPOL firmados. En **Configuración → Seguridad empresarial → Abrir RPOL**, selecciona el archivo. Ramal verifica la firma y muestra la huella de la clave pública para confirmarla por un canal independiente con TI. Si ya hay una clave de confianza, debe coincidir. Ramal acepta únicamente archivos RPOL.

La clave local puede modificarla el usuario. Para imponer la política, TI debe instalar la clave pública a nivel de máquina.

| Sistema | Clave pública administrada | Política administrada |
|---|---|---|
| Linux y macOS | `/etc/ramal/enterprise-public-key` | `/etc/ramal/enterprise.rpol` |
| Windows | `C:\ProgramData\Ramal\enterprise-public-key` | `C:\ProgramData\Ramal\enterprise.rpol` |

La política de máquina tiene prioridad. En Unix, el archivo y su directorio deben pertenecer a root y no admitir escritura de grupo u otros. En Windows, configura ACL que permitan escribir solo a administradores. Las políticas anteriores en `enterprise.json` quedan bloqueadas hasta su sustitución por un RPOL. TI debe migrar las políticas de máquina y retirar el archivo anterior.

### Correo obligatorio

En el generador activa **Exigir un correo antes de trabajar en Ramal**. El campo `required_mail` controla el requisito. `required_mail_patterns` admite una lista opcional de patrones como `*@empresa.example`. El único comodín es `*`. Sin patrones se acepta cualquier correo válido.

Al cargar la política, Ramal solicita el correo si falta o deja de cumplir los patrones. Hasta guardarlo no permite acceder a los repositorios ni a las funciones de trabajo. El correo se guarda en el perfil local y se incluye en los registros de auditoría. La declaración del correo no verifica la titularidad de la cuenta.

## Crear una política firmada

Genera un par RSA de 3072 bits en el entorno de administración con Python 3 y OpenSSL.

```sh
python3 scripts/enterprise-policy.py keygen --private empresa-private.pem --public enterprise-public-key
python3 scripts/enterprise-policy.py sign --policy enterprise.json --private empresa-private.pem --out enterprise.rpol --days 90
```

En el generador HTML puedes pegar la clave privada RSA PEM (PKCS#8 o PKCS#1) y pulsar **Firmar y descargar .rpol**. El navegador necesita WebCrypto con RSA-PSS. El archivo contiene la clave pública derivada y el JWT firmado. El HTML procesa los datos localmente y no incluye la clave privada en el archivo. Usa un equipo de administración confiable y custodia la clave privada en un almacén protegido. El script genera la clave privada sin cifrar y con permisos 0600 en Unix.

El JWT usa PS256 (RSA-PSS con SHA-256 y una sal de 32 bytes). Ramal admite claves RSA estándar de 2048 a 8192 bits y recomienda 3072 bits para nuevas claves. La huella SHA-256 se calcula sobre la clave pública DER en formato SubjectPublicKeyInfo. Se aceptan claves públicas PEM SPKI o PKCS#1, y base64url de SPKI DER.

Las claves y políticas Ed25519 anteriores requieren migración. Genera un nuevo par RSA, firma de nuevo la política y sustituye la clave de confianza mediante administración antes de importar el nuevo RPOL.

El JWT incluye emisor, destinatario y caducidad. Ramal rechaza firmas inválidas y políticas caducadas. Distribuye el mismo RPOL a todo el equipo. La política y el JWT son legibles y no deben contener secretos. Cada documento importado tiene un límite de 64 KiB.

### Correos por empresa

Cada empresa puede definir `git_email_patterns` y, para Codex, `ai_email_patterns`. El único comodín es `*` y la comparación abarca el correo completo sin distinguir mayúsculas. Ejemplo de empresa para el generador HTML

```json
{
  "id": "empresa-a",
  "name": "Empresa A",
  "git_email_patterns": ["*@empresa-a.example"],
  "ai_email_patterns": ["*@empresa-a.example"],
  "repositories": ["https://github.com/empresa-a/*"],
  "provider": "codex"
}
```

Cada persona guarda su correo Git en la pestaña de la empresa. Git debe estar configurado con ese correo para autor y confirmador. Para Codex, Ramal consulta el correo de la cuenta autenticada y lo compara directamente con los patrones y correos autorizados. No hace falta registrar el correo de IA localmente.

Por ejemplo, la empresa B puede autorizar `*@empresa-a.example` en sus `ai_email_patterns` si la cuenta de Codex la proporciona la empresa A. Se pueden añadir varios patrones y correos exactos mediante `ai_emails`. La coincidencia con cualquiera de ellos autoriza la cuenta. Los patrones de IA requieren el proveedor Codex, que permite consultar la cuenta autenticada.

Los patrones y la configuración local de Git no demuestran la titularidad de un correo. Para verificar identidad corporativa se necesitan controles del proveedor o un servicio de identidad administrado. La firma protege la integridad de la política mientras el sistema operativo proteja la clave y la aplicación. La caducidad limita la reutilización de políticas antiguas. La revocación inmediata requiere sustituir la clave o la política mediante la administración del equipo.

## Permisos y nombres de rama

### Acceso a repositorios

El generador permite elegir `repository_access`: `unrestricted` conserva el comportamiento anterior; `company_only` exige al menos un remoto y que todas sus URL efectivas de lectura y escritura coincidan con reglas de las empresas; `company_or_local` permite también repositorios sin remotos. Las URL pueden corresponder a diferentes empresas. Si Git no puede resolver alguna URL, Ramal bloquea el acceso. Una política antigua sin este campo equivale a `unrestricted`.

Ramal comprueba los remotos al cargar el repositorio y vuelve a comprobarlos aproximadamente cada dos segundos mientras se muestra. Si dejan de cumplir la política, bloquea su vista y acciones; una operación ya iniciada puede continuar. Los cambios externos pueden tardar ese intervalo en detectarse. Para generar mensajes con IA siguen siendo necesarias las comprobaciones adicionales de empresa e identidad descritas arriba.

Estas opciones son controles de la aplicación, no una barrera de seguridad frente al usuario del equipo. No impiden usar otra copia de Git, otra aplicación o la terminal, ni protegen frente a modificar la aplicación o una política o clave bajo control del usuario. Para imponer restricciones se necesitan cuentas sin privilegios y controles administrados del sistema y la red, junto con permisos, reglas de ramas y autenticación en el servidor Git. Ninguna aplicación local puede garantizar por sí sola el bloqueo si el usuario administra la máquina.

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

El campo opcional `forge_clis` limita las CLI de forges que Ramal puede ejecutar. Admite `gh`, `glab` y `gt`. Si se omite o vale `null`, se permiten las tres por compatibilidad. Una lista vacía las deshabilita todas. Las operaciones de PR requieren también `pull_requests`. La restricción se aplica a los procesos iniciados por Ramal y no controla la terminal integrada ni Git.

En Configuración → Configuración de CLI de forges, cada pestaña permite consultar las cuentas y sus servidores. La consulta puede contactar con el servidor para verificar las credenciales. Algunas versiones solo ofrecen información limitada. Ramal no muestra ni almacena tokens.

Seguridad empresarial muestra los permisos con una marca verde o una cruz roja. La guía de configuración de IA incluye instrucciones y enlaces oficiales para Codex, GitHub Copilot y Ollama, además de los datos que debe proporcionar la administración para una pasarela corporativa. Los comandos se copian para ejecutarlos en una terminal. Instalar un proveedor no modifica la política.

Las empresas aparecen en pestañas en Seguridad empresarial y en el generador HTML. En Ramal, cada pestaña muestra el proveedor, los repositorios y los correos autorizados. En el generador permite editar los datos de esa empresa.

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
  "forge_clis": ["gh", "gt"],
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

Antes de generar, Ramal consulta `account/read` del servidor local de Codex y compara el correo con la lista. Si no puede obtenerlo o no coincide, detiene el envío. Una cuenta autenticada mediante clave API puede no proporcionar correo. Sin `ai_emails` ni `ai_email_patterns` no se verifica la cuenta de IA. Los correos Git se siguen comprobando por separado.

Esta verificación se admite actualmente para Codex. Copilot, Ollama y la pasarela no admiten esta lista. La identidad se consulta en un proceso separado del envío. Para garantías corporativas frente a cambios de sesión o manipulación local, aplica también controles en el proveedor o la pasarela.

Ramal no impone un límite de tamaño al diff del commit. Si el proveedor rechaza la entrada por su ventana de contexto, se muestra un error. Se mantienen las comprobaciones de secretos y archivos binarios.

## Auditoría local

En **Configuración → Seguridad empresarial → Auditoría empresarial local**, exporta un archivo `.raudit`. Ramal registra la apertura y el cierre normal, la aplicación o el bloqueo de la política al cambiarla y la exportación. No genera registros periódicos. Si Ramal termina inesperadamente, la sesión queda sin cierre registrado. Los cambios de estado y los bloqueos quedan registrados. Cada entrada es un JWT firmado y enlazado con la huella SHA-256 de la anterior. Al cambiar la política se guardan el documento original, su huella y la configuración aplicada.

La clave de auditoría Ed25519 se genera localmente y es independiente de la clave RSA que firma las políticas. La clave privada se guarda en el directorio de datos de Ramal, bajo `enterprise-audit/signing-key.pk8`. En Unix se restringen los permisos del directorio y los archivos. En Windows se depende de los permisos del perfil de usuario. La exportación contiene la clave pública y el historial completo. Puede incluir información interna de la política.

Para verificar la exportación con Python 3 y OpenSSL

```sh
python3 scripts/verify-enterprise-audit.py ramal-audit.raudit \
  --audit-public-key audit-public-key.txt \
  --policy-public-key enterprise-public-key
```

En **Copiar clave pública de auditoría** puedes obtener la clave para registrarla por un canal independiente antes de la auditoría. Guárdala como texto base64url en `audit-public-key.txt`. La clave pública de política debe proceder de TI. Sin estas claves, el verificador avisa de que no ha comprobado la identidad de la clave de auditoría o la firma de la política. Los registros históricos de políticas JSON sin firma siguen identificándose como tales.

Abre el [verificador HTML](verificador-auditoria.html) o guárdalo desde Ramal con **Guardar verificador HTML…**. Selecciona el archivo y añade las claves públicas de confianza si están disponibles. El informe muestra las sesiones por política y señala los cierres ausentes. Los registros antiguos sin identificador de sesión se muestran como sesiones sin cierre confirmado. Cuando Ramal está cerrado o suspendido pueden existir huecos. Las fechas proceden del reloj local. Un usuario con acceso a la clave privada puede fabricar registros, y puede borrar el historial o restaurar una copia anterior. Para acreditar uso continuo o impedir alteraciones por el propietario del equipo se requieren controles externos, como un servicio de sellado de tiempo y un registro administrado.

Puedes limitar las observaciones mostradas con `--from 2026-01-01T00:00:00Z` y `--to 2026-01-31T23:59:59Z`. El verificador comprueba siempre la cadena completa. La exportación conserva todos los registros para permitir esa comprobación.
