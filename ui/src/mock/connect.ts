import type { Connect, Family } from '../connect/types'
import { act, has, query } from './words'

const live = has('live')
const connecting = has('connecting')

const NOTE: Record<Family, string> = {
  neo: 'Enciéndelo y ponlo en el suelo. Cometa se conecta sola.',
  fpv: 'Conecta la radio por USB y enciende el dron.',
  mav: 'Escucha a cualquier dron con ArduPilot o PX4.',
  usb: 'Conecta la placa por USB, sin hélices. Solo lectura.',
  sim: 'Practica con física real, sin dron.',
}

const PATH: Record<Family, [string, string, string][]> = {
  neo: [
    ['Bluetooth', 'Buscar el dron y pedirle la clave', 'DJI-NEO-4F2A encontrado'],
    ['Wi-Fi', 'Unirse a la red del dron', 'Uniéndose a DJI-NEO-4F2A'],
    ['Vídeo y mandos', '', ''],
  ],
  fpv: [
    ['Radio', 'Abrir el puerto USB', 'CP2102N a 921600 baudios'],
    ['Dron', 'Recibir su telemetría', 'Esperando a Betaflight'],
  ],
  mav: [
    ['Enlace', 'Abrir la dirección UDP', 'Escuchando en el puerto 14550'],
    ['Dron', 'Recibir su primer latido', 'Esperando un latido'],
  ],
  usb: [
    ['Puerto', 'Buscar la placa', 'STM32 en COM4'],
    ['Lectura', 'Leer versión, sensores y batería', 'Leyendo la configuración'],
  ],
  sim: [],
}

export function family(id: Family): Connect {
  const problem = has('problem')
  return {
    family: id,
    stage: connecting ? 'connecting' : live ? 'live' : problem ? 'error' : 'idle',
    note: live ? 'Conectado.' : NOTE[id],
    tone: live ? 'ok' : 'idle',
    go: act(live ? 'Ir a la cabina' : connecting ? 'Conectando' : id === 'sim' ? 'Volar' : 'Conectar'),
    stop: live ? act('Desconectar') : connecting ? act('Cancelar') : null,
    steps: PATH[id].map(([label, todo, now], i) => ({
      label,
      detail: live ? '' : connecting && i < 2 ? now : todo,
      state: live || (connecting && i === 0) ? 'done' : connecting && i === 1 ? 'now' : 'todo',
    })),
    problem: problem
      ? {
          title: id === 'neo' ? 'No encontramos el dron' : 'No hay respuesta',
          detail:
            id === 'neo'
              ? 'Comprueba que está encendido, a menos de 5 m, y que la app de DJI está cerrada.'
              : 'Comprueba que el dron tiene batería y que el cable USB transmite datos.',
          tone: 'warn',
        }
      : null,
    neo: { ssid: 'DJI-NEO-4F2A', hasKey: true, paired: true },
    fpv: {
      ports: [{ value: 'a', label: 'CP2102N, ELRS 2,4 GHz' }],
      port: 'a',
      channel: '5',
      channels: ['5', '6', '7', '8'].map((n) => ({ value: n, label: `CH${n}` })),
      baud: '921600',
      bauds: [
        { value: '921600', label: '921k' },
        { value: '400000', label: '400k' },
        { value: '115200', label: '115k' },
      ],
      angle: true,
      video: {
        devices: [{ value: 'x', label: 'USB3 Video (gafas HD)' }],
        device: 'x',
        open: false,
        note: 'La imagen de las gafas entra por la capturadora.',
        tone: 'idle',
      },
    },
    mav: {
      endpoint: 'udpin:0.0.0.0:14550',
      presets: [
        { label: 'Simulador SITL', endpoint: 'udpin:0.0.0.0:14550' },
        { label: 'DroneBridge', endpoint: 'udpout:192.168.2.1:14550' },
      ],
      host: '',
    },
    sim: {
      craft: 'neo',
      crafts: [
        { value: 'neo', label: 'Neo, estable' },
        { value: 'whoop', label: 'Whoop, manual' },
      ],
      scenes: [
        { id: 'forest', name: 'Encinar', detail: '', picture: '/img/Encinar.png' },
        { id: 'lake', name: 'Embalse', detail: '', picture: '/img/Embalse.jpg' },
      ],
      scene: 'forest',
    },
  }
}

export const connect = family((query.get('family') as Family | null) ?? 'neo')
