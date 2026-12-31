# Conexión entre Rust y PHP

## Base

La rama parte de `b682abd` (PR #54), que seguía abierto sobre `8d5b8f5` de `main`. Los PR #49, #50, #51 y #53 cubren traducción y compilación, datos SQLite, ejecución en Rust y arranque de suites pequeñas, respectivamente. El inventario de la aplicación compartida pertenece a `codex/one-application`.

El recorrido de `suite test` y `suite run` es `runner/run.php → runner/pool.php → runner/dispatch.php → runner/worker.php → unit/octane-task.php → unit/adapter.php`. El controlador comprueba la configuración y prepara las bases. El pool arranca otro Laravel, cierra las conexiones antes del fork y publica un socket Unix por slot y por lote. El Rust generado reserva un slot mediante un lock de archivo y abre el socket. En un lote compartido, conserva el socket y el proceso PHP después de un cierre correcto. Un caso aislado usa un proceso propio, y los casos marcados como frescos vuelven a arrancar PHP. `migration/octane.php` también sirve el modo manual con FIFOs. `src/octane.rs` y `src/pool.rs` gestionan otro recorrido por HTTP, con procesos y reservas propios.

## Un caso por el socket

Traza de Linux con un trabajador, en el primer caso de un lote ya compilado. El caso consulta el recuento inicial de usuarios de SQLite, crea uno, hace `GET /bridge-check` y comprueba el estado y el objeto JSON. Laravel ejecuta esa petición mediante su cliente de pruebas dentro del proceso PHP. Rust recibe un handle del objeto de respuesta y una copia de estado, cabeceras y cuerpo para resolver las aserciones que soporta.

| Dirección | Mensaje | Bytes |
| --- | --- | ---: |
| Rust → PHP | Orden `keep` con lote y caso | 17 |
| PHP → Rust | Modo `reuse` | 6 |
| PHP → Rust | Contexto de PHPUnit | 16 |
| Rust → PHP | Recuento inicial | 30 |
| PHP → Rust | Recuento entero | 4 |
| Rust → PHP | Crear por factory | 62 |
| PHP → Rust | Handle del modelo | 7 |
| Rust → PHP | Método, URL y opciones de la petición | 57 |
| PHP → Rust | Handle y datos de la respuesta | 1.059 |
| Rust → PHP | Orden de teardown | 9 |
| PHP → Rust | Resultado nulo del teardown | 3 |
| Rust → PHP | Fin de la sesión | 7 |
| PHP → Rust | Confirmación `done` y disponibilidad `ready` | 5 + 6 |

Son 14 mensajes lógicos y 1.288 bytes con los delimitadores. Rust envió 182 bytes en diez escrituras y PHP 1.106 bytes en siete. La orden de apertura se dividió en cinco escrituras. PHP escribió juntas las dos líneas finales. En el siguiente caso del mismo slot se conserva la conexión y se omite el mensaje de modo.

Las líneas llevan un identificador de operación y valores con etiquetas ASCII. Hay enteros decimales, booleanos y nulos, arrays de pares, handles de objetos, streams y callbacks, y floats codificados con sus bits. Las cadenas gráficas cortas viajan directamente. El grueso del ejemplo HTTP son cadenas en hexadecimal, entre ellas cabeceras que contienen espacios. Las cadenas largas con repeticiones exactas tienen representaciones abreviadas. Las respuestas PHP pueden solicitar callbacks de Rust antes de devolver un resultado, también durante el cierre.

PHP envía `done` después del teardown y la limpieza. En un lote compartido, `ready` permite conservar el canal. En un caso aislado, Rust cierra su escritura y espera el `ok` del supervisor, que sólo se envía al comprobar el estado de salida. El supervisor puede cerrar el socket aunque un subprocesso iniciado por el caso todavía tenga un descriptor heredado. Dar por correcto un caso al recibir el resultado de la última aserción eliminaría esa comprobación.
