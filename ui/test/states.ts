// Written by the test `the_page_knows_every_shape_the_core_sends`. Do not edit.
import type { Slices } from '../src/bridge/types'

export const states: { [K in keyof Slices]: Slices[K][] } = {
  "aim": [
    null,
    {
      "x": 0,
      "y": 0,
      "label": "Piloto virtual, 0 m",
      "tone": "info",
      "ring": null
    },
    {
      "x": 0,
      "y": 0,
      "label": "Punto de observación, 0 m",
      "tone": "info",
      "ring": [
        [
          0,
          0
        ]
      ]
    }
  ],
  "alerts": [
    {
      "main": null,
      "second": null,
      "toasts": []
    },
    {
      "main": null,
      "second": {
        "title": "WASD y flechas para volar",
        "detail": "L aterriza",
        "tone": "info"
      },
      "toasts": []
    },
    {
      "main": {
        "title": "Seguro activo con los motores en marcha",
        "detail": "Pulsa Aterrizar.",
        "tone": "warn"
      },
      "second": null,
      "toasts": []
    },
    {
      "main": {
        "title": "Sin GPS",
        "detail": "Espera un momento",
        "tone": "warn"
      },
      "second": null,
      "toasts": [
        {
          "title": "Foto guardada",
          "detail": "Ver en Vuelos",
          "tone": "ok",
          "id": 0
        }
      ]
    },
    {
      "main": {
        "title": "Sin datos desde hace 0 s",
        "detail": "El dron aplicará su propia maniobra; no la podemos comprobar.",
        "tone": "danger"
      },
      "second": null,
      "toasts": []
    },
    {
      "main": {
        "title": "Sin telemetría del dron",
        "detail": "El control sigue activo, pero no llega confirmación.",
        "tone": "danger"
      },
      "second": null,
      "toasts": []
    }
  ],
  "around": [
    {
      "wind": null,
      "zone": {
        "text": "Zona sin comprobar",
        "tone": "idle"
      }
    },
    {
      "wind": {
        "text": "0 m/s",
        "from": 0,
        "tone": "ok"
      },
      "zone": null
    },
    {
      "wind": {
        "text": "0 m/s",
        "from": 0,
        "tone": "ok"
      },
      "zone": {
        "text": "Zona sin comprobar",
        "tone": "idle"
      }
    }
  ],
  "basemap": [
    null,
    {
      "revision": 0,
      "streets": null,
      "heights": {
        "deepest": 0,
        "bounds": [
          0,
          0,
          0,
          0
        ],
        "credit": "Mapzen · EU-DEM, Copernicus · SRTM"
      },
      "aerial": {
        "deepest": 0,
        "bounds": [
          0,
          0,
          0,
          0
        ],
        "credit": "PNOA · IGN / CNIG · CC BY 0 scne.es"
      },
      "topo": null,
      "forest": null
    },
    {
      "revision": 0,
      "streets": {
        "deepest": 0,
        "bounds": [
          0,
          0,
          0,
          0
        ],
        "credit": "© OpenStreetMap contributors · Protomaps"
      },
      "heights": {
        "deepest": 0,
        "bounds": [
          0,
          0,
          0,
          0
        ],
        "credit": "Mapzen · EU-DEM, Copernicus · SRTM"
      },
      "aerial": {
        "deepest": 0,
        "bounds": [
          0,
          0,
          0,
          0
        ],
        "credit": "PNOA · IGN / CNIG · CC BY 0 scne.es"
      },
      "topo": {
        "deepest": 0,
        "bounds": [
          0,
          0,
          0,
          0
        ],
        "credit": "MTN · IGN / CNIG · CC BY 0 scne.es"
      },
      "forest": {
        "deepest": 0,
        "bounds": [
          0,
          0,
          0,
          0
        ],
        "credit": "ICGC · Cobertes del sòl 0 · Catalunya · CC BY 0"
      }
    }
  ],
  "boxes": [
    [],
    [
      {
        "x": 0,
        "y": 0,
        "w": 0,
        "h": 0,
        "label": "Guía: Copas",
        "tone": "ok"
      }
    ]
  ],
  "confirm": [
    null,
    {
      "id": 0,
      "title": "Despegar sin GPS",
      "body": "",
      "points": [
        "Primera línea",
        "Segunda línea"
      ],
      "yes": "Despegar",
      "no": "Cancelar",
      "tone": "danger",
      "keyCheck": "waiting"
    },
    {
      "id": 0,
      "title": "Salir",
      "body": "Una línea",
      "points": [],
      "yes": "Salir",
      "no": "Cancelar",
      "tone": "plain",
      "keyCheck": null
    }
  ],
  "connect": [
    {
      "family": "fpv",
      "stage": "idle",
      "note": "Conecta la radio por USB y enciende el dron.",
      "tone": "idle",
      "go": {
        "label": "Conectar",
        "can": false,
        "why": "Elige el puerto de la radio."
      },
      "stop": null,
      "steps": [
        {
          "label": "Radio",
          "detail": "Abrir el puerto USB",
          "state": "todo"
        },
        {
          "label": "Dron",
          "detail": "Recibir su telemetría",
          "state": "todo"
        }
      ],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [
          {
            "value": "COM0",
            "label": "COM0 · Silicon Labs CP0x (0c0:ea0)",
            "disabled": false
          },
          {
            "value": "COM0",
            "label": "COM0 · ELRS",
            "disabled": false
          }
        ],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [
          {
            "value": "0",
            "label": "0 · USB Video",
            "disabled": false
          }
        ],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "fpv",
      "stage": "live",
      "note": "Sin señal",
      "tone": "danger",
      "go": {
        "label": "Ir a la cabina",
        "can": true,
        "why": null
      },
      "stop": {
        "label": "Desconectar",
        "can": true,
        "why": null
      },
      "steps": [
        {
          "label": "Radio",
          "detail": "Abrir el puerto USB",
          "state": "done"
        },
        {
          "label": "Dron",
          "detail": "Recibir su telemetría",
          "state": "done"
        }
      ],
      "problem": {
        "title": "Esperando el modo de Betaflight",
        "detail": "Hasta entonces no se puede armar.",
        "tone": "warn"
      },
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "fpv",
      "stage": "live",
      "note": "Vídeo HEVC activo",
      "tone": "ok",
      "go": {
        "label": "Ir a la cabina",
        "can": true,
        "why": null
      },
      "stop": {
        "label": "Desconectar",
        "can": true,
        "why": null
      },
      "steps": [
        {
          "label": "Radio",
          "detail": "Abrir el puerto USB",
          "state": "done"
        },
        {
          "label": "Dron",
          "detail": "Recibir su telemetría",
          "state": "done"
        }
      ],
      "problem": {
        "title": "El dron se nivela solo, la altura la llevas tú",
        "detail": "El gas mínimo no desarma. LB + RB durante 0 s desarma, también en vuelo.",
        "tone": "info"
      },
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": false,
        "level": [
          0,
          0
        ]
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "mav",
      "stage": "idle",
      "note": "Escucha a cualquier dron con ArduPilot o PX0.",
      "tone": "idle",
      "go": {
        "label": "Conectar",
        "can": true,
        "why": null
      },
      "stop": null,
      "steps": [
        {
          "label": "Enlace",
          "detail": "Abrir la dirección UDP",
          "state": "todo"
        },
        {
          "label": "Dron",
          "detail": "Recibir su primer latido",
          "state": "todo"
        }
      ],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "mav",
      "stage": "live",
      "note": "Conectado.",
      "tone": "ok",
      "go": {
        "label": "Ir a la cabina",
        "can": true,
        "why": null
      },
      "stop": {
        "label": "Desconectar",
        "can": true,
        "why": null
      },
      "steps": [
        {
          "label": "Enlace",
          "detail": "Abrir la dirección UDP",
          "state": "done"
        },
        {
          "label": "Dron",
          "detail": "Recibir su primer latido",
          "state": "done"
        }
      ],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "neo",
      "stage": "error",
      "note": "No se pudo conectar",
      "tone": "danger",
      "go": {
        "label": "Reintentar",
        "can": true,
        "why": null
      },
      "stop": null,
      "steps": [
        {
          "label": "Bluetooth",
          "detail": "Buscar el dron y pedirle la clave",
          "state": "done"
        },
        {
          "label": "Wi-Fi",
          "detail": "Unirse a la red del dron",
          "state": "failed"
        },
        {
          "label": "Vídeo y mandos",
          "detail": "Recibir su primera imagen",
          "state": "todo"
        }
      ],
      "problem": {
        "title": "No se obtuvo IP",
        "detail": "Comprueba que está encendido, a menos de 0 m, y que la app de DJI está cerrada.",
        "tone": "danger"
      },
      "offers": [
        {
          "does": "connect.repair",
          "label": "Emparejar de nuevo"
        },
        {
          "does": "connect.udp",
          "label": "Ya estoy en su red"
        }
      ],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "neo",
      "stage": "idle",
      "note": "Enciéndelo y ponlo en el suelo. Cometa se conecta sola.",
      "tone": "idle",
      "go": {
        "label": "Conectar",
        "can": true,
        "why": null
      },
      "stop": null,
      "steps": [
        {
          "label": "Bluetooth",
          "detail": "Buscar el dron y pedirle la clave",
          "state": "todo"
        },
        {
          "label": "Wi-Fi",
          "detail": "Unirse a la red del dron",
          "state": "todo"
        },
        {
          "label": "Vídeo y mandos",
          "detail": "Recibir su primera imagen",
          "state": "todo"
        }
      ],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "neo",
      "stage": "live",
      "note": "Conectado.",
      "tone": "ok",
      "go": {
        "label": "Ir a la cabina",
        "can": true,
        "why": null
      },
      "stop": {
        "label": "Desconectar",
        "can": true,
        "why": null
      },
      "steps": [
        {
          "label": "Bluetooth",
          "detail": "Buscar el dron y pedirle la clave",
          "state": "done"
        },
        {
          "label": "Wi-Fi",
          "detail": "Unirse a la red del dron",
          "state": "done"
        },
        {
          "label": "Vídeo y mandos",
          "detail": "Recibir su primera imagen",
          "state": "now"
        }
      ],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "neo",
      "stage": "live",
      "note": "Sin señal",
      "tone": "danger",
      "go": {
        "label": "Ir a la cabina",
        "can": true,
        "why": null
      },
      "stop": {
        "label": "Desconectar",
        "can": true,
        "why": null
      },
      "steps": [
        {
          "label": "Bluetooth",
          "detail": "Buscar el dron y pedirle la clave",
          "state": "done"
        },
        {
          "label": "Wi-Fi",
          "detail": "Unirse a la red del dron",
          "state": "done"
        },
        {
          "label": "Vídeo y mandos",
          "detail": "Recibir su primera imagen",
          "state": "now"
        }
      ],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "sim",
      "stage": "idle",
      "note": "Practica con física real, sin dron.",
      "tone": "idle",
      "go": {
        "label": "Volar",
        "can": true,
        "why": null
      },
      "stop": null,
      "steps": [],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "sim",
      "stage": "live",
      "note": "En marcha.",
      "tone": "ok",
      "go": {
        "label": "Ir a la cabina",
        "can": true,
        "why": null
      },
      "stop": {
        "label": "Salir del simulador",
        "can": true,
        "why": null
      },
      "steps": [],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    },
    {
      "family": "usb",
      "stage": "idle",
      "note": "Conecta la placa por USB, sin hélices. Solo lectura.",
      "tone": "idle",
      "go": {
        "label": "Conectar",
        "can": false,
        "why": "Conecta la placa por USB."
      },
      "stop": null,
      "steps": [
        {
          "label": "Puerto",
          "detail": "Buscar la placa",
          "state": "todo"
        },
        {
          "label": "Lectura",
          "detail": "Leer versión, sensores y batería",
          "state": "todo"
        }
      ],
      "problem": null,
      "offers": [],
      "neo": {
        "ssid": "",
        "hasKey": false
      },
      "fpv": {
        "ports": [],
        "port": "",
        "searching": false,
        "channel": "0",
        "channels": [
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          },
          {
            "value": "0",
            "label": "CH0"
          }
        ],
        "baud": "0",
        "bauds": [
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          },
          {
            "value": "0",
            "label": "0k"
          }
        ],
        "angle": null,
        "level": null
      },
      "video": {
        "devices": [],
        "device": "",
        "open": false,
        "can": false,
        "note": "Llega con retraso: para pilotar, usa las gafas.",
        "tone": "idle",
        "manual": null
      },
      "mav": {
        "endpoint": "udpin:0:0",
        "presets": [
          {
            "value": "udpout:0:0",
            "label": "DroneBridge"
          },
          {
            "value": "udpin:0:0",
            "label": "Simulador SITL"
          }
        ],
        "note": "Cometa escucha en ese puerto.",
        "tone": "idle"
      },
      "usb": {
        "ports": [],
        "port": ""
      },
      "sim": {
        "craft": "neo",
        "crafts": [
          {
            "value": "neo",
            "label": "Neo, estable",
            "detail": "Se queda quieto al soltar los mandos."
          },
          {
            "value": "gas",
            "label": "Meteor0, gas manual",
            "detail": "El gas se queda donde lo dejas, como en la radio."
          },
          {
            "value": "angle",
            "label": "Meteor0, Angle",
            "detail": "Se nivela solo y ayuda a mantener la altura."
          },
          {
            "value": "acro",
            "label": "Meteor0, Acro",
            "detail": "Sin nivelar: para practicar freestyle."
          }
        ]
      }
    }
  ],
  "deck": [
    {
      "safe": null,
      "main": null,
      "arm": null,
      "home": null,
      "force": null,
      "input": null,
      "mode": null,
      "photo": null,
      "record": null,
      "capture": null,
      "stream": null,
      "vision": null,
      "gimbal": null
    },
    {
      "safe": null,
      "main": null,
      "arm": null,
      "home": null,
      "force": null,
      "input": null,
      "mode": null,
      "photo": {
        "label": "Foto",
        "can": true,
        "why": null
      },
      "record": {
        "label": "Grabar",
        "can": true,
        "why": null,
        "on": false,
        "since": null
      },
      "capture": null,
      "stream": {
        "label": "Emitir",
        "can": true,
        "why": "Simulación local",
        "on": false
      },
      "vision": {
        "label": "Visión",
        "can": true,
        "why": null,
        "on": false
      },
      "gimbal": null
    },
    {
      "safe": null,
      "main": null,
      "arm": {
        "label": "Activar control",
        "can": true,
        "why": null,
        "on": false
      },
      "home": null,
      "force": null,
      "input": null,
      "mode": null,
      "photo": {
        "label": "Foto",
        "can": true,
        "why": null
      },
      "record": null,
      "capture": {
        "label": "HDMI",
        "can": true,
        "why": "Vídeo externo",
        "on": false
      },
      "stream": null,
      "vision": {
        "label": "Visión",
        "can": true,
        "why": null,
        "on": false
      },
      "gimbal": null
    },
    {
      "safe": null,
      "main": {
        "label": "Iniciar subida",
        "can": false,
        "why": "Sin confirmar",
        "does": "takeoff",
        "kind": "primary"
      },
      "arm": {
        "label": "Desarmar",
        "can": true,
        "why": "LB + RB, 0 s",
        "on": true
      },
      "home": null,
      "force": null,
      "input": null,
      "mode": null,
      "photo": {
        "label": "Foto",
        "can": true,
        "why": null
      },
      "record": null,
      "capture": {
        "label": "HDMI",
        "can": true,
        "why": "Vídeo externo",
        "on": false
      },
      "stream": null,
      "vision": {
        "label": "Visión",
        "can": true,
        "why": null,
        "on": false
      },
      "gimbal": null
    },
    {
      "safe": {
        "label": "Mandos activos",
        "can": true,
        "why": null,
        "on": false
      },
      "main": {
        "label": "Aterrizar",
        "can": true,
        "why": null,
        "does": "land",
        "kind": "primary"
      },
      "arm": null,
      "home": {
        "label": "Volver a casa",
        "can": false,
        "why": "El piloto automático real sigue bloqueado."
      },
      "force": {
        "label": "Aterrizar ya",
        "can": true,
        "why": "Mantén pulsado un segundo"
      },
      "input": null,
      "mode": {
        "label": "Modo normal",
        "can": true,
        "why": "Gas al 0 %",
        "sport": false
      },
      "photo": {
        "label": "Foto",
        "can": true,
        "why": null
      },
      "record": {
        "label": "Grabar",
        "can": true,
        "why": null,
        "on": false,
        "since": null
      },
      "capture": null,
      "stream": {
        "label": "Emitir",
        "can": true,
        "why": "Simulación local",
        "on": false
      },
      "vision": {
        "label": "Visión",
        "can": true,
        "why": null,
        "on": false
      },
      "gimbal": {
        "can": true,
        "target": 0
      }
    },
    {
      "safe": {
        "label": "Mandos activos",
        "can": true,
        "why": null,
        "on": false
      },
      "main": {
        "label": "Aterrizar",
        "can": true,
        "why": null,
        "does": "land",
        "kind": "primary"
      },
      "arm": null,
      "home": {
        "label": "Volver a casa",
        "can": true,
        "why": null
      },
      "force": {
        "label": "Aterrizar ya",
        "can": true,
        "why": "Mantén pulsado un segundo"
      },
      "input": null,
      "mode": {
        "label": "Modo normal",
        "can": true,
        "why": "Gas al 0 %",
        "sport": false
      },
      "photo": {
        "label": "Foto",
        "can": true,
        "why": null
      },
      "record": {
        "label": "Grabar",
        "can": true,
        "why": null,
        "on": false,
        "since": null
      },
      "capture": null,
      "stream": {
        "label": "Emitir",
        "can": true,
        "why": "Simulación local",
        "on": false
      },
      "vision": {
        "label": "Visión",
        "can": true,
        "why": null,
        "on": false
      },
      "gimbal": {
        "can": true,
        "target": 0
      }
    },
    {
      "safe": {
        "label": "Mandos activos",
        "can": true,
        "why": null,
        "on": false
      },
      "main": {
        "label": "Aterrizar",
        "can": true,
        "why": null,
        "does": "land",
        "kind": "primary"
      },
      "arm": null,
      "home": {
        "label": "Volver a casa",
        "can": true,
        "why": null
      },
      "force": {
        "label": "Aterrizar ya",
        "can": true,
        "why": "Mantén pulsado un segundo"
      },
      "input": null,
      "mode": {
        "label": "Modo normal",
        "can": true,
        "why": "Gas al 0 %",
        "sport": false
      },
      "photo": {
        "label": "Foto",
        "can": true,
        "why": null
      },
      "record": {
        "label": "Parar",
        "can": true,
        "why": null,
        "on": true,
        "since": 0
      },
      "capture": null,
      "stream": {
        "label": "Emitir",
        "can": true,
        "why": "Simulación local",
        "on": false
      },
      "vision": {
        "label": "Visión",
        "can": true,
        "why": null,
        "on": false
      },
      "gimbal": {
        "can": true,
        "target": 0
      }
    },
    {
      "safe": {
        "label": "Seguro",
        "can": true,
        "why": null,
        "on": true
      },
      "main": {
        "label": "Despegar",
        "can": false,
        "why": "Batería sin datos recientes",
        "does": "takeoff",
        "kind": "primary"
      },
      "arm": null,
      "home": {
        "label": "Volver a casa",
        "can": false,
        "why": "SEGURO activo: tócalo para armar y vuelve a pulsar RTH"
      },
      "force": null,
      "input": {
        "label": "Mando",
        "can": false,
        "why": "Activa SEGURO antes de cambiar la fuente",
        "now": "pad"
      },
      "mode": {
        "label": "Modo normal",
        "can": true,
        "why": "Gas al 0 %",
        "sport": false
      },
      "photo": {
        "label": "Foto",
        "can": true,
        "why": null
      },
      "record": {
        "label": "Grabar",
        "can": true,
        "why": null,
        "on": false,
        "since": null
      },
      "capture": null,
      "stream": {
        "label": "Emitir",
        "can": true,
        "why": "Simulación local",
        "on": false
      },
      "vision": {
        "label": "Visión",
        "can": true,
        "why": null,
        "on": false
      },
      "gimbal": {
        "can": false,
        "target": 0
      }
    }
  ],
  "diagnosis": [
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "OSD",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "0 min",
          "tone": "warn"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": [
        "Batería sin datos recientes",
        "Bloquea el despegue. Un descenso activo continúa."
      ]
    },
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "OSD",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "0 s",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Decodificador",
          "value": "CPU",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": []
    },
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "OSD",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Decodificador",
          "value": "CPU",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": []
    },
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "OSD",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": [
        "Desarmado"
      ]
    },
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "OSD",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": [
        "Sin confirmar"
      ]
    },
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "OSD",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": [
        "Sin validación de banco. Quitar SEGURO no arma ni despega."
      ]
    },
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "OSD",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": []
    },
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "0 s",
          "tone": "warn"
        },
        {
          "label": "OSD",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "0 ms",
          "tone": "idle"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": []
    },
    {
      "rows": [
        {
          "label": "Enlace",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "OSD",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Batería",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Vídeo",
          "value": "0 fps",
          "tone": "idle"
        },
        {
          "label": "Último fotograma",
          "value": "—",
          "tone": "idle"
        },
        {
          "label": "Decodificados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Errores",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados",
          "value": "0",
          "tone": "idle"
        },
        {
          "label": "Descartados por antigüedad (>0 ms)",
          "value": "0",
          "tone": "idle"
        }
      ],
      "notes": [
        "Bloquea el despegue. Un descenso activo continúa."
      ]
    }
  ],
  "flight": [
    {
      "source": "clip",
      "name": "Simulador",
      "link": {
        "stage": "live",
        "text": "",
        "tone": "ok",
        "age": "0 ms"
      },
      "flying": false,
      "airborne": null,
      "battery": null,
      "gps": null,
      "heightLabel": "Altura",
      "readings": []
    },
    {
      "source": "elrs",
      "name": "ELRS",
      "link": {
        "stage": "live",
        "text": "",
        "tone": "ok",
        "age": "0 ms"
      },
      "flying": true,
      "airborne": 0,
      "battery": {
        "percent": 0,
        "volts": 0,
        "tone": "ok",
        "stale": false
      },
      "gps": {
        "satellites": 0,
        "tone": "ok",
        "home": "Punto de casa fijado"
      },
      "heightLabel": "Altitud",
      "readings": [
        "throttle",
        "height",
        "speed",
        "distance"
      ]
    },
    {
      "source": "elrs",
      "name": "ELRS",
      "link": {
        "stage": "lost",
        "text": "Sin señal",
        "tone": "danger",
        "age": "0 ms"
      },
      "flying": false,
      "airborne": 0,
      "battery": {
        "percent": 0,
        "volts": 0,
        "tone": "ok",
        "stale": false
      },
      "gps": null,
      "heightLabel": "Altitud",
      "readings": [
        "throttle",
        "climb"
      ]
    },
    {
      "source": "mavlink",
      "name": "MAVLink",
      "link": {
        "stage": "live",
        "text": "",
        "tone": "ok",
        "age": "0 ms"
      },
      "flying": true,
      "airborne": 0,
      "battery": {
        "percent": 0,
        "volts": 0,
        "tone": "ok",
        "stale": false
      },
      "gps": {
        "satellites": 0,
        "tone": "ok",
        "home": "Punto de casa fijado"
      },
      "heightLabel": "Altura",
      "readings": [
        "height",
        "speed",
        "climb",
        "distance"
      ]
    },
    {
      "source": "neo",
      "name": "DJI Neo",
      "link": {
        "stage": "live",
        "text": "",
        "tone": "ok",
        "age": "0 ms"
      },
      "flying": false,
      "airborne": 0,
      "battery": {
        "percent": null,
        "volts": null,
        "tone": "warn",
        "stale": true
      },
      "gps": {
        "satellites": 0,
        "tone": "warn",
        "home": "Sin punto de casa"
      },
      "heightLabel": "Altura",
      "readings": [
        "height",
        "speed",
        "climb",
        "distance"
      ]
    },
    {
      "source": "neo",
      "name": "DJI Neo",
      "link": {
        "stage": "live",
        "text": "",
        "tone": "ok",
        "age": "0 ms"
      },
      "flying": true,
      "airborne": 0,
      "battery": {
        "percent": 0,
        "volts": 0,
        "tone": "ok",
        "stale": false
      },
      "gps": {
        "satellites": 0,
        "tone": "ok",
        "home": "Punto de casa fijado"
      },
      "heightLabel": "Altura",
      "readings": [
        "height",
        "speed",
        "climb",
        "distance"
      ]
    },
    {
      "source": "neo",
      "name": "DJI Neo",
      "link": {
        "stage": "lost",
        "text": "Sin señal",
        "tone": "danger",
        "age": "0 s"
      },
      "flying": true,
      "airborne": 0,
      "battery": {
        "percent": null,
        "volts": null,
        "tone": "idle",
        "stale": true
      },
      "gps": {
        "satellites": 0,
        "tone": "idle",
        "home": "Punto de casa fijado"
      },
      "heightLabel": "Altura",
      "readings": [
        "height",
        "speed",
        "climb",
        "distance"
      ]
    },
    {
      "source": "none",
      "name": "Sin dron",
      "link": {
        "stage": "error",
        "text": "No se pudo conectar",
        "tone": "danger",
        "age": ""
      },
      "flying": false,
      "airborne": null,
      "battery": null,
      "gps": null,
      "heightLabel": "Altura",
      "readings": []
    },
    {
      "source": "none",
      "name": "Sin dron",
      "link": {
        "stage": "off",
        "text": "Sin conexión",
        "tone": "idle",
        "age": ""
      },
      "flying": false,
      "airborne": null,
      "battery": null,
      "gps": null,
      "heightLabel": "Altura",
      "readings": []
    },
    {
      "source": "sim",
      "name": "Simulador",
      "link": {
        "stage": "live",
        "text": "",
        "tone": "ok",
        "age": "0 ms"
      },
      "flying": true,
      "airborne": 0,
      "battery": {
        "percent": 0,
        "volts": 0,
        "tone": "ok",
        "stale": false
      },
      "gps": {
        "satellites": 0,
        "tone": "ok",
        "home": "Punto de casa fijado"
      },
      "heightLabel": "Altura",
      "readings": [
        "height",
        "speed",
        "climb",
        "distance"
      ]
    }
  ],
  "hold": [
    0
  ],
  "mini": [
    null,
    {
      "ground": null,
      "scale": "",
      "note": "Sin GPS",
      "lost": "",
      "trail": [],
      "route": [],
      "marks": []
    },
    {
      "ground": null,
      "scale": "0 m",
      "note": "",
      "lost": "",
      "trail": [
        [
          0,
          0
        ],
        [
          0,
          0
        ]
      ],
      "route": [],
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        },
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        }
      ]
    },
    {
      "ground": null,
      "scale": "0 m",
      "note": "",
      "lost": "",
      "trail": [],
      "route": [],
      "marks": [
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        }
      ]
    },
    {
      "ground": null,
      "scale": "0 m",
      "note": "",
      "lost": "",
      "trail": [],
      "route": [],
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        },
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        }
      ]
    },
    {
      "ground": {
        "src": "world/demo-ortho-z0.jpg",
        "x": 0,
        "y": 0,
        "w": 0,
        "h": 0
      },
      "scale": "0 m",
      "note": "",
      "lost": "",
      "trail": [],
      "route": [],
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        },
        {
          "kind": "pilot",
          "turn": null,
          "label": "0 m S",
          "stale": false,
          "x": 0,
          "y": 0
        },
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        }
      ]
    },
    {
      "ground": {
        "src": "world/demo-ortho-z0.jpg",
        "x": 0,
        "y": 0,
        "w": 0,
        "h": 0
      },
      "scale": "0 m",
      "note": "",
      "lost": "",
      "trail": [],
      "route": [],
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        },
        {
          "kind": "pilot",
          "turn": null,
          "label": "0 m SE",
          "stale": false,
          "x": 0,
          "y": 0
        },
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "x": 0,
          "y": 0
        }
      ]
    }
  ],
  "motion": [
    {
      "roll": 0,
      "pitch": 0,
      "heading": 0,
      "height": 0,
      "speed": 0,
      "climb": 0,
      "distance": 0,
      "sticks": [
        0,
        0,
        0,
        0
      ],
      "gimbal": 0,
      "throttle": 0
    },
    {
      "roll": 0,
      "pitch": 0,
      "heading": 0,
      "height": 0,
      "speed": 0,
      "climb": 0,
      "distance": 0,
      "sticks": [
        0,
        0,
        0,
        0
      ],
      "gimbal": 0,
      "throttle": null
    },
    {
      "roll": null,
      "pitch": null,
      "heading": 0,
      "height": null,
      "speed": 0,
      "climb": 0,
      "distance": 0,
      "sticks": [
        0,
        0,
        0,
        0
      ],
      "gimbal": 0,
      "throttle": 0
    },
    {
      "roll": null,
      "pitch": null,
      "heading": null,
      "height": null,
      "speed": null,
      "climb": null,
      "distance": null,
      "sticks": [
        0,
        0,
        0,
        0
      ],
      "gimbal": 0,
      "throttle": null
    },
    {
      "roll": null,
      "pitch": null,
      "heading": null,
      "height": null,
      "speed": null,
      "climb": null,
      "distance": null,
      "sticks": [
        0,
        0,
        0,
        0
      ],
      "gimbal": null,
      "throttle": null
    }
  ],
  "picture": [
    {
      "live": false,
      "title": "Esperando el vídeo",
      "detail": "El dron ya responde. La imagen tarda unos segundos.",
      "fill": false,
      "inset": null,
      "credit": ""
    },
    {
      "live": false,
      "title": "Esperando el vídeo",
      "detail": "El dron ya responde. La imagen tarda unos segundos.",
      "fill": false,
      "inset": {
        "label": "HDMI"
      },
      "credit": ""
    },
    {
      "live": false,
      "title": "No se pudo conectar",
      "detail": "No se obtuvo IP",
      "fill": false,
      "inset": null,
      "credit": ""
    },
    {
      "live": false,
      "title": "Preparando la escena",
      "detail": "",
      "fill": true,
      "inset": null,
      "credit": ""
    },
    {
      "live": false,
      "title": "Sin conexión",
      "detail": "Enciende el dron y pulsa Conectar",
      "fill": false,
      "inset": null,
      "credit": ""
    },
    {
      "live": false,
      "title": "Sin imagen",
      "detail": "Abre la capturadora HDMI para ver la imagen de las gafas.",
      "fill": false,
      "inset": null,
      "credit": ""
    },
    {
      "live": false,
      "title": "Sin imagen",
      "detail": "MAVLink solo trae la telemetría.",
      "fill": false,
      "inset": null,
      "credit": ""
    },
    {
      "live": false,
      "title": "Sin vídeo",
      "detail": "Este equipo no puede abrir el vídeo de ejemplo.",
      "fill": false,
      "inset": null,
      "credit": ""
    },
    {
      "live": true,
      "title": "",
      "detail": "",
      "fill": true,
      "inset": null,
      "credit": "PNOA y MDT, IGN/CNIG, CC BY 0 scne.es"
    }
  ],
  "practice": [
    null,
    {
      "paused": false,
      "clip": null,
      "scene": "El Encinar",
      "lesson": null,
      "drill": null,
      "crashed": false
    },
    {
      "paused": false,
      "clip": null,
      "scene": "El Encinar",
      "lesson": null,
      "drill": {
        "step": 0,
        "label": "Mantén posición",
        "detail": "Quieto aquí",
        "time": "0 s",
        "progress": 0,
        "done": false
      },
      "crashed": false
    },
    {
      "paused": false,
      "clip": null,
      "scene": "El Encinar",
      "lesson": {
        "state": "ready",
        "title": "Buscar",
        "status": "Simulación local",
        "detail": "0 × 0 m",
        "tone": "info",
        "start": {
          "label": "Iniciar simulación",
          "can": false,
          "why": null
        }
      },
      "drill": null,
      "crashed": false
    },
    {
      "paused": false,
      "clip": null,
      "scene": "El Encinar",
      "lesson": {
        "state": "running",
        "title": "Sígueme",
        "status": "Simulación local",
        "detail": "0 s",
        "tone": "info",
        "start": null
      },
      "drill": null,
      "crashed": false
    },
    {
      "paused": false,
      "clip": null,
      "scene": "El Encinar",
      "lesson": {
        "state": "running",
        "title": "Vigilar",
        "status": "Simulación local",
        "detail": "0 s",
        "tone": "info",
        "start": null
      },
      "drill": null,
      "crashed": false
    },
    {
      "paused": false,
      "clip": {
        "paused": false,
        "chapter": 0,
        "chapters": [
          "Bosque",
          "Fauna",
          "Incendio"
        ],
        "at": 0,
        "length": 0
      },
      "scene": "El Encinar",
      "lesson": null,
      "drill": null,
      "crashed": false
    }
  ],
  "settings": [
    {
      "values": {
        "gain": 0,
        "expo": 0,
        "deadzone": 0,
        "hover_throttle": 0,
        "mode": 0,
        "invert_throttle": false,
        "invert_yaw": false,
        "invert_pitch": false,
        "invert_roll": false,
        "batt_land_soc": 0,
        "geofence_alt_m": 0,
        "geofence_dist_m": 0,
        "geofence_land": false,
        "gps_takeoff_min": 0,
        "gps_stable_s": 0,
        "alert_sound": true,
        "sound_volume": 0,
        "hud": true,
        "video_fill": false,
        "fast_render": false,
        "capture_link": false,
        "reduced_motion": false,
        "ui_zoom": 0,
        "check_updates": false,
        "detect_conf": 0,
        "detect_mode": "Surveillance",
        "detect_sound": true,
        "detect_vibration": true,
        "enaire_show": true,
        "enaire_aero": true,
        "enaire_urbano": true,
        "enaire_infra": true,
        "weather_enabled": false,
        "weather_block_takeoff": false,
        "traffic_enabled": false
      },
      "limits": {
        "gain": [
          0,
          0,
          0
        ],
        "expo": [
          0,
          0,
          0
        ],
        "deadzone": [
          0,
          0,
          0
        ],
        "hover_throttle": [
          0,
          0,
          0
        ],
        "batt_land_soc": [
          0,
          0,
          0
        ],
        "geofence_alt_m": [
          0,
          0,
          0
        ],
        "geofence_dist_m": [
          0,
          0,
          0
        ],
        "gps_takeoff_min": [
          0,
          0,
          0
        ],
        "gps_stable_s": [
          0,
          0,
          0
        ],
        "detect_conf": [
          0,
          0,
          0
        ],
        "sound_volume": [
          0,
          0,
          0
        ],
        "ui_zoom": [
          0,
          0,
          0
        ]
      }
    }
  ],
  "spots": [
    {
      "marks": [],
      "trail": []
    },
    {
      "marks": [
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        }
      ],
      "trail": []
    },
    {
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        },
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        }
      ],
      "trail": [
        [
          0,
          0
        ],
        [
          0,
          0
        ]
      ]
    },
    {
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        },
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        }
      ],
      "trail": []
    },
    {
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        },
        {
          "kind": "pilot",
          "turn": null,
          "label": "0 m S",
          "stale": false,
          "at": [
            0,
            0
          ]
        },
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        }
      ],
      "trail": []
    },
    {
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        },
        {
          "kind": "pilot",
          "turn": null,
          "label": "0 m SE",
          "stale": false,
          "at": [
            0,
            0
          ]
        },
        {
          "kind": "drone",
          "turn": 0,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        }
      ],
      "trail": []
    },
    {
      "marks": [
        {
          "kind": "home",
          "turn": null,
          "label": "",
          "stale": false,
          "at": [
            0,
            0
          ]
        }
      ],
      "trail": []
    }
  ],
  "trace": [
    {
      "heights": [
        0,
        0
      ],
      "top": 0,
      "photos": [
        0
      ],
      "takes": [
        [
          0,
          0
        ]
      ]
    },
    {
      "heights": [],
      "top": 0,
      "photos": [],
      "takes": []
    }
  ],
  "view": [
    {
      "page": "connect",
      "at": null,
      "lang": "es",
      "viewer": false,
      "hud": true,
      "fullscreen": false,
      "parts": [
        "heading",
        "horizon",
        "speed",
        "height",
        "battery",
        "summary",
        "link",
        "map"
      ],
      "still": false,
      "unseen": 0,
      "update": null,
      "version": "0",
      "os": "mac"
    },
    {
      "page": "settings",
      "at": "stream",
      "lang": "es",
      "viewer": false,
      "hud": true,
      "fullscreen": false,
      "parts": [
        "heading",
        "horizon",
        "speed",
        "height",
        "battery",
        "summary",
        "link",
        "map"
      ],
      "still": false,
      "unseen": 0,
      "update": null,
      "version": "0",
      "os": "mac"
    },
    {
      "page": null,
      "at": null,
      "lang": "es",
      "viewer": false,
      "hud": true,
      "fullscreen": false,
      "parts": [
        "heading",
        "horizon",
        "speed",
        "height",
        "battery",
        "summary",
        "link",
        "map"
      ],
      "still": false,
      "unseen": 0,
      "update": null,
      "version": "0",
      "os": "mac"
    }
  ]
}
