# Banco USB

Revisa en la mesa una controladora Betaflight por su cable USB, en macOS o Windows. Cometa **solo lee**: no configura, no calibra, no mueve motores, no borra la memoria ni actualiza el firmware. Eso se hace en Betaflight Configurator.

> **Quita las hélices antes de conectar una batería.** Cometa no bloquea el armado.

Las comprobaciones de perfil comparan la placa con un **Meteor75 Pro P1 / HD** (Betaflight 4.5.3, placa `BETAFPVG473`). El banco se ha probado con capturas y una placa simulada; **está pendiente de comprobarse con una placa real**.

![Banco USB con el dibujo de la placa y el resumen de comprobaciones](img/app/bench-es.webp)

## Conectar

1. Cierra Betaflight Configurator: solo un programa puede usar el puerto.
2. Usa un cable de datos, sin batería.
3. Sal del simulador y desconecta cualquier dron.
4. Ve a **Conexión › Betaflight**, elige la **Placa** y pulsa **Conectar**. La lista no abre ningún puerto.

El dibujo de la placa se inclina como la de verdad, con **Cabeceo** (positivo con el morro arriba), **Alabeo** y **Rumbo** debajo. Abajo están las cinco partes. **Desconectar** cierra el puerto. Mientras estás en esta página, los botones de vuelo del mando no actúan.

## Resumen

Dice **Todo en orden** o cuántas cosas hay que revisar, con la explicación de cada una. Lo correcto se pliega en **Comprobaciones bien**, y lo que no aplica, en **Sin comprobar**.

| Comprobación | Qué se espera |
|---|---|
| Conexión, firmware y placa | Betaflight, API 1.46 a 1.49. Perfil: 4.5.3 y `BETAFPVG473` |
| Sensores | Giroscopio y acelerómetro, sin barómetro, brújula ni GPS |
| Ciclo y carga | 280 a 340 µs, carga por debajo del 70 %, sin errores I2C |
| Temperatura del procesador | Por debajo de 70 °C |
| Banderas de armado | En la mesa son normales, entre otras, `RXLOSS` (sin emisora) y `DSHOT_TELEM` (sin batería). `CLI` se quita desenchufando y volviendo a enchufar |
| Reposo | Plano (menos de 3°), 1 G y giroscopio quieto |
| Batería | Sin batería, **Sin batería, solo USB**. Con ella, 1S, 3,7 V o más y consumo bajo 0,3 A |
| Caja negra | Lista y con menos del 80 % usado |
| Modos | `ARM` AUX1 1700–2100, `ANGLE` AUX2 900–1300, `HORIZON` AUX2 1300–1700, tortuga AUX3 1700–2100, `BEEPER` AUX4 1700–2100 |
| Receptor y puertos | CRSF en `UART3`, `VCP` para MSP. Avisa si `TELEMETRY` está apagada; falla con `RX_MSP` |
| Failsafe configurado | `DROP` con 1,5 s |

Con otra placa Betaflight, lo que es propio del perfil pasa a **Sin comprobar**.

Si sale **El dron está armado**, quita la batería sin acercar las manos a las hélices.

- **Guardar el informe** crea un `.md` y un `.json` donde elijas. El identificador de la placa y el número de serie USB van enmascarados.
- **Buscar versiones nuevas** consulta GitHub solo al pulsarlo y guarda la respuesta 24 horas.
- Al final, **lecturas pedidas** y **rechazadas**: las rechazadas deben ser 0.

## Ejes

Comprueba que la placa gira hacia donde toca. Sin batería, pulsa **Empezar la prueba** y haz los seis movimientos, volviendo a plana entre cada uno: inclinar a la derecha y a la izquierda, subir y bajar el morro, girar a la derecha y a la izquierda.

Cada paso dice **Responde bien**, **Responde al revés**, **Se mueve otro eje** o **Sin respuesta**. Si no sale 6 de 6, revisa la orientación de la placa en Configurator antes de volar.

## Receptor

Muestra los canales y las dos palancas. Sin emisora dice **No llega la emisora**, y es normal. Con una enlazada, cada barra tiene que seguir a su palanca o interruptor.

## Failsafe

Comprueba qué hace la placa si pierde la emisora. Quita las hélices, pulsa **Empezar la prueba** y sigue los pasos: con la emisora encendida, apágala, deja que Cometa vea bajar el gas (a 1050 µs o menos) y vuelve a encenderla. Falla si el receptor no nota la pérdida en 15 s o si el gas no baja.

Es una prueba en la mesa: no sustituye a probar el failsafe de tu equipo según su fabricante.

## Caja negra

**Descargar la caja negra** copia la memoria a un archivo `.bbl` de tu ordenador y lo relee para comprobar su SHA-256. La placa no se borra. Durante la descarga no se hacen lecturas en vivo y puedes cancelarla. No se puede con la placa armada, con la memoria vacía o con un firmware sin MSP v2. Al terminar lista los vuelos con fecha (o **Sin fecha**), voltaje y tamaño.

## Si algo falla

- **No aparece la placa**: prueba otro cable. La lista solo enseña puertos USB de controladoras.
- **Puerto ocupado**: cierra Betaflight Configurator.
- **Se desenchufa**: Cometa espera 8 s y reconecta sola. Si no vuelve, desenchúfala y vuelve a enchufarla.
