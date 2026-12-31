# Conexión entre Rust y PHP

## Base

La rama parte de `b682abd` (PR #54), que seguía abierto sobre `8d5b8f5` de `main`. Los PR #49, #50, #51 y #53 cubren traducción y compilación, datos SQLite, ejecución en Rust y arranque de suites pequeñas, respectivamente. El inventario de la aplicación compartida pertenece a `codex/one-application`. Durante las mediciones, #54 entró a `main` como `4610ce3`, con el mismo árbol que la base medida.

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

PHP envía `done` después del teardown y la limpieza. En un lote compartido, `ready` permite conservar el canal. En un caso aislado, Rust cierra su escritura y espera el `ok` del supervisor, que sólo se envía al comprobar el estado de salida. El supervisor puede cerrar el socket aunque un subproceso iniciado por el caso todavía tenga un descriptor heredado. Dar por correcto un caso al recibir el resultado de la última aserción eliminaría esa comprobación.

## Alojamiento

Medianas de tres ejecuciones en `c61358fbbe94`, Debian 13.7, Linux 6.18.64, Intel Xeon Platinum 8573C con cuota de cuatro CPU y 16 GiB. Rust 1.101.0 con LLVM, PHP CLI 8.5.14, Laravel 13.50.0, Octane 2.28.0, Pest 5.5.0 y PostgreSQL 17.12. Las celdas indican **reloj (s) / CPU de usuario y sistema (s) / pico de PSS (MiB)**. PSS es la suma del árbol de procesos a cada muestra de `smaps_rollup`, con una pausa de 10 ms entre muestras. Los procesos del clúster dedicado de PostgreSQL también se incluyen en esa suite. Se alternó el orden de las variantes en las rondas. Se usaron cuatro trabajadores, salvo Pest en serie, y se limitó la compilación a dos trabajos.

La fixture sintética repite el caso de la traza con cuatro casos en un archivo, 2.400 en 24 archivos y 64 en cuatro archivos con PostgreSQL. Se guardaron las traducciones en Git antes de compilar. La primera columna del pool incluye la compilación desde un directorio de salida nuevo. La repetición usa los binarios ya compilados. Pasaron todos los casos en el pool y en ambos modos de Pest.

| Suite | Pool, primera | Pool, repetición | Pest | Pest paralelo |
| --- | ---: | ---: | ---: | ---: |
| SQLite, 4 | 3,046 / 5,276 / 366,6 | 1,242 / 1,958 / 184,5 | 0,551 / 0,550 / 68,8 | 1,428 / 2,314 / 120,4 |
| SQLite, 2.400 | 10,960 / 30,963 / 394,8 | 7,048 / 21,324 / 198,9 | 24,160 / 24,084 / 119,7 | 9,528 / 30,101 / 358,2 |
| PostgreSQL, 64 | 3,296 / 6,961 / 436,8 | 1,886 / 3,994 / 236,1 | 1,573 / 1,565 / 127,8 | 1,433 / 3,943 / 331,3 |

Se hicieron dos prototipos que comprueban las mismas filas y la misma respuesta HTTP. Las cifras siguientes son diagnósticas. El cliente HTTP del prototipo arranca FrankenPHP 1.14.3 con PHP 8.6.1 ZTS y el worker de Laravel Octane. La ruta abre y revierte su propia transacción y despacha la ruta de la fixture. La variante embebida enlaza `libphp` 8.5.14 ZTS, usa cuatro hilos y arranca y termina una petición SAPI por caso. Ejecuta las aserciones en una subclase del `TestCase` de la aplicación. PostgreSQL parte del esquema ya migrado en ambos prototipos. Ninguno carga los binarios generados, ejecuta las clausuras Rust o reproduce el ciclo de vida completo de Pest.

| Suite | Octane y FrankenPHP por HTTP | PHP embebido en hilos |
| --- | ---: | ---: |
| SQLite, 4 | 1,239 / 2,825 / 195,2 | 0,905 / 2,764 / 107,6 |
| SQLite, 2.400 | 3,894 / 12,727 / 208,3 | 142,940 / 545,516 / 236,6 al detener la prueba sin resultado completo |
| PostgreSQL, 64 | 0,826 / 2,270 / 239,9 | 0,988 / 3,381 / 153,2 |

| Garantía | Pool con fork y reutilización | Octane y FrankenPHP | PHP embebido con ZTS |
| --- | --- | --- | --- |
| Estado estático | Un hijo aislado hereda el estado del padre y sus cambios mueren con él. Un lote compartido conserva las definiciones y aplica el teardown de la fixture. | Una variable estática del probe aumentó entre peticiones del mismo worker. El sandbox de Octane comparte esa tabla de PHP. | El probe de peticiones SAPI completas reinició una variable estática y liberó un alias de clase. El entorno del proceso sigue compartido. |
| `exit()` y fatal | El supervisor exige el cierre del protocolo y el éxito del proceso. Conserva el pool tras la pérdida de un hijo. | `exit(7)` reinició el worker y la petición devolvió HTTP 200 vacío. El fatal del motor reinició el worker con estado 255 y dejó HTTP 200 con una respuesta parcial. Hace falta un acuse explícito del caso. | El prototipo registró como fallidos `exit(0)`, `exit(7)` y un fatal de PHP. Un fallo nativo puede terminar también el proceso de pruebas entero. |
| Límite | El supervisor mide tiempo de pared y puede terminar el proceso de la prueba y sus descendientes. | El límite de un segundo reinició al worker durante el probe con `sleep(2)` y devolvió HTTP 500. Falta demostrar la cancelación de extensiones bloqueadas con el resto de workers activo. | Un timeout del llamador no permite terminar arbitrariamente un hilo PHP y seguir usando sus extensiones con garantías. |
| Transacción | El caso usa el PDO de su slot para fixtures y peticiones. El controlador y el pool purgan sus conexiones antes de bifurcar. | El probe pasó porque la escritura y la petición interna usaron el mismo PDO. Una petición independiente de un test que tenga una transacción abierta puede caer en otro worker y no ver sus filas. | El probe usó la conexión de su propia petición y pasó la comprobación de visibilidad y rollback. |
| Dobles y tiempo falso | La selección de procesos aísla los dobles `alias:` y `overload:`. Los hooks y el mantenimiento de `Sleep::fake()` se ejecutan en el PHP del caso. | El alias creado por Mockery seguía definido después de `Mockery::close()`. El estado falso del cliente no acompaña a otra petición o a otro worker. | Una petición completa libera las definiciones. Una máquina compartida entre casos dentro de la misma petición conserva las clases. El prototipo no ejecutó la matriz de Mockery y `Sleep::fake()` de Pest. |
| Instalación | PHP CLI con `pcntl`, `posix`, las extensiones del proyecto y `laravel/octane`. | Binario FrankenPHP ZTS con las extensiones adecuadas, Laravel Octane y configuración del servidor. | Biblioteca y cabeceras PHP ZTS para la plataforma, extensiones ZTS y compilador C para el prototipo. |

Pest en serie gana en las dos suites pequeñas. El pool repite la suite grande más rápido que Pest paralelo, con menos CPU y PSS. El prototipo HTTP gana tiempo sobre el pool caliente en la carga grande, con más PSS y sin paridad de aislamiento. La integración de una opción requiere demostrar que mantiene el resultado del caso, sus callbacks, su transacción y sus dobles.

## Coste del transporte

Cinco perfiles adicionales usaron un trabajador y los cuatro casos SQLite ya compilados. Las marcas se tomaron con `hrtime()` y `getrusage()`. En esta tabla, cada par indica **reloj / CPU PHP en ms**. PSS es el pico de toda la corrida, que tuvo una mediana de 125 MiB. El inicio más lento incluye carga de clases y la primera migración SQLite. Las medianas de las fases se calculan por separado.

| Fase | Primer caso del slot | Siguiente caso con el socket conservado |
| --- | ---: | ---: |
| Laravel del controlador | 93,94 / 93,94 | — |
| Laravel del pool | 126,42 / 126,21 | — |
| Configurar el slot después del fork | 1,44 / 1,44 | — |
| Preparar la fixture y su aplicación | 127,78 / 127,04 | 2,79 / 2,79 |
| Consultar el recuento y crear el modelo | 21,52 / 21,52 | 0,86 / 0,86 |
| Petición HTTP dentro de Laravel | 18,57 / 18,57 | 1,40 / 1,40 |
| Desde la respuesta de Laravel hasta la orden de teardown | 0,38 / 0,16 | 0,22 / 0,11 |
| Teardown hasta recibir la orden de fin | 12,75 / 12,46 | 0,33 / 0,29 |
| Limpiar la sesión y publicar disponibilidad | 0,78 / 0,78 | 0,17 / 0,17 |
| Desde la orden de caso hasta `ready`, o entre dos `ready` | 208,87 / 204,53 | 7,31 / 6,11 |

El fork tardó 2,62 ms de reloj entre la marca del padre y la primera del hijo. En el caso reutilizado, la preparación de la fixture, Laravel, las consultas y el teardown ocuparon en conjunto una mediana de 5,89 ms de reloj y 5,20 ms de CPU PHP. El resto por caso fue 1,44 ms de reloj y 0,90 ms de CPU PHP. Ese resto incluye el cambio de caso de Octane, el puente, el trabajo de Rust y esperas. Acota el coste de sustituir el transporte. La diferencia entre la petición y la orden de teardown incluye serialización, transferencia y las aserciones de Rust.

Se probó una sola escritura por orden de caso, una orden que une teardown y final, y ASCII compacto para las cadenas de cabecera que contienen espacios. La orden combinada conserva el intercambio de callbacks de PHP durante el teardown. La traza del prototipo bajó de 14 a 13 mensajes, de 17 a 12 escrituras y de 1.288 a 814 bytes. La respuesta de Laravel bajó de 1.059 a 585 bytes. Se dejaron el acuse del supervisor y el socket reutilizable.

Tres parejas alternadas base–prototipo, prototipo–base, base–prototipo. Se mantuvieron los cuatro trabajadores y dos compiladores, los mismos casos y las traducciones guardadas. Se verificaron los veredictos de todos los casos por archivo y nombre. Cada celda indica **reloj (s) / CPU (s) / pico de PSS (MiB)**.

| Suite | Base, primera | Prototipo, primera | Base, repetición | Prototipo, repetición |
| --- | ---: | ---: | ---: | ---: |
| SQLite, 4 | 2,157 / 3,868 / 364,4 | 2,212 / 3,925 / 367,6 | 0,882 / 1,501 / 201,9 | 0,832 / 1,351 / 191,8 |
| SQLite, 2.400 | 10,372 / 29,971 / 393,6 | 10,551 / 28,966 / 394,9 | 6,443 / 19,401 / 201,3 | 6,286 / 19,078 / 200,4 |
| PostgreSQL, 64 | 3,168 / 6,813 / 443,0 | 3,347 / 6,833 / 447,2 | 1,787 / 3,815 / 238,7 | 1,756 / 3,750 / 234,8 |

Las repeticiones de SQLite con cuatro casos fluctuaron entre 0,768 y 1,170 s en la base y entre 0,764 y 0,899 s en el prototipo. En la suite grande, se ahorraron 157 ms en la mediana caliente y la mediana de primera ejecución subió 179 ms. Retiré las tres variantes de transporte por el coste de mantener el protocolo y la falta de una mejora clara de extremo a extremo.

La traza del lote compartido ya muestra lecturas bloqueantes en el socket de cada caso. El supervisor intercala avisos de actividad con sondeos para la publicación de bases y lotes, la muerte del proceso y su límite. Un caso puede dejar un programa con un descriptor del slot abierto. Quitar el sondeo de salida sin otra notificación impediría distinguir ese caso de uno que sigue vivo. No probé una sustitución completa de esas notificaciones.

## Conservar el pool entre ejecuciones

Con un trabajador, se editó sólo el caso seleccionado de SQLite. En tres repeticiones se sustituyó `assertOk()` por `assertStatus(200)` y se cambió su título para forzar un lote nuevo en cada muestra. Las tres volvieron a traducir y compilar el caso y lo aprobaron. La duración mediana fue **1,019 s de reloj / 1,290 s de CPU / 219,3 MiB de PSS máximo**.

Un pool ya iniciado ocupó **44,2 MiB de PSS** durante cinco muestras en espera, antes de admitir el primer caso. El controlador que lo acompaña ocupó otros **35,1 MiB**. Desde la entrada en el pool hasta comenzar a escuchar transcurrieron **0,177 s de reloj / 0,177 s de CPU PHP**. Esto acota la parte de arranque del pool que una segunda invocación podría evitar, cerca del 17 % de la mediana de la edición si toda esa fase estuviera en su camino crítico. Parte coincide con la compilación. La medición mantuvo abierta una espera del pool actual. La ganancia efectiva entre dos comandos requeriría su propio experimento con un proceso residente.

El controlador sigue siendo responsable de validar la aplicación y sus bases por ejecución. Un pool guardado puede retener rutas y configuración construidas, clases de Composer, proveedores, callbacks y estado de servicios. El manifiesto de invalidación tendría que cubrir los archivos del código y los paquetes instalados, los symlinks y archivos generados, la configuración efectiva de PHP y sus extensiones, variables y archivos de entorno, los hooks de preparación y los datos externos que lea el arranque. Un proveedor puede leer entradas ajenas al árbol del proyecto o consultar una base o servicio al iniciar. Comprobar `composer.lock`, el estado de Git y `.env` deja fuera esas dependencias. Sin una comprobación completa, el pool residente queda fuera de la rama.

## Fork por caso frente al reset actual

Tres pares más compararon los mismos binarios con `shared = []` y con el valor por defecto. El orden fue fork–reset, reset–fork y fork–reset. Las dos variantes usaron el directorio de caché creado por `suite test` durante el experimento de edición. Todos los veredictos coincidieron. Las celdas indican **reloj (s) / CPU (s) / pico de PSS (MiB)**.

| Suite | Fork por caso | Reset con el canal conservado |
| --- | ---: | ---: |
| SQLite, 4 | 0,509 / 0,723 / 150,3 | 0,490 / 0,717 / 152,4 |
| SQLite, 2.400 | 38,549 / 135,350 / 196,9 | 7,660 / 23,121 / 199,6 |
| PostgreSQL, 64 | 2,946 / 7,624 / 256,0 | 2,293 / 4,492 / 240,8 |

La diferencia incluye el coste de preparar Laravel y la base en cada proceso nuevo, además de bifurcar. En 2.400 casos, el reset que ya trae el pool redujo el reloj en un 80 % con 2,7 MiB más de pico de PSS. Los casos con dobles que necesitan definiciones de clase exclusivas siguen necesitando su frontera de proceso.
