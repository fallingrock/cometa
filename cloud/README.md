# Cloud: Cometapp Cloud

Proyectos Cloudflare para `cometapp.org`:

- `cloud/site`: web pública estática (Worker `cometa-site`, solo assets) en `cometapp.org` y `www.cometapp.org`.
- `cloud/app`: panel y API (Worker `cometa-app`) en `app.cometapp.org`, con D1 `cometa-cloud` y R2 `cometa-media`.

Usa el CLI `cf` (local al proyecto con `pnpm exec cf`, versión fijada en `package.json`). No usa Wrangler.

## Requisitos previos

1. Cuenta Cloudflare autenticada: `pnpm exec cf auth whoami`.
2. **R2 activado en el dashboard** (requiere método de pago aunque el uso sea gratuito) y bucket `cometa-media` creado:
   ```bash
   cd cloud/app
   pnpm exec cf r2 buckets create --name cometa-media --location-hint weur
   ```
3. D1 creada y migrada (la base ya existe con id `8e44d025-71df-436e-bfe0-aa65f969b6c0`):
   ```bash
   pnpm exec cf d1 migrations apply 8e44d025-71df-436e-bfe0-aa65f969b6c0
   ```
4. Aplicaciones OAuth creadas a mano en GitHub y Google Cloud:
   - GitHub → Settings → Developer settings → OAuth Apps:
     - Homepage URL: `https://app.cometapp.org/`
     - Authorization callback URL: `https://app.cometapp.org/auth/github/callback`
   - Google Cloud → APIs & Services → Credentials → OAuth client ID (Web application):
     - Authorized redirect URI: `https://app.cometapp.org/auth/google/callback`
   - Copia los client ID y secret a un fichero `.env` temporal (permisos 600, fuera del repo o ignorado por git) y añade `AUTH_SECRET` (32 bytes aleatorios). **Nunca** pongas `DEV_LOGIN_EMAIL` en producción.

## Despliegue

```bash
cd cloud/site
pnpm install
pnpm run build
pnpm exec cf deploy

cd ../app
pnpm install
pnpm run typecheck
pnpm run build
# Obligatorio antes de desplegar: sin las migraciones pendientes (p. ej. 0004) falla la subida de vídeos.
pnpm exec cf d1 migrations apply 8e44d025-71df-436e-bfe0-aa65f969b6c0
pnpm exec cf deploy --secrets-file /ruta/privada/cometa-cloud.env
```

`cloudflare.config.ts` fija los dominios personalizados (`cometapp.org`, `www.cometapp.org`, `app.cometapp.org`); el despliegue crea los registros DNS del Worker automáticamente. Las migraciones remotas se aplican aparte con `cf d1 migrations apply`.

Ejemplo de `cometa-cloud.env` (solo para `--secrets-file`):

```dotenv
AUTH_SECRET=<32 bytes aleatorios en hex>
GITHUB_CLIENT_ID=
GITHUB_CLIENT_SECRET=
GOOGLE_CLIENT_ID=
GOOGLE_CLIENT_SECRET=
```

Un proveedor solo aparece en la web si su client ID y secret no están vacíos.

## Desarrollo local

```bash
cd cloud/app
pnpm install
pnpm run typecheck
pnpm run build
pnpm exec cf dev --port 8787
```

`.dev.vars` (ignorado por git; copia `.dev.vars.example`) permite usar `DEV_LOGIN_EMAIL=dev@cometapp.local` y entrar en `http://127.0.0.1:8787/auth/dev`. Con el servidor local levantado:

```bash
node scripts/smoke.mjs
COMETA_CLOUD_TEST_BASE=http://127.0.0.1:8787 \
  cargo test -p cometa-core --test integration cloud_worker:: -- --ignored --nocapture
```

- `scripts/smoke.mjs` prueba salud, sesión, flujo de dispositivo, subida simple y multiparte (>20 MiB), manifiesto, `Range`, cabina en vivo, borrado de archivo y de cuenta.
- `cloud_worker` prueba el cliente Rust real (flujo de dispositivo, manifiesto, subida multiparte, sincronización incremental, vivo y revocación).

El servidor local simula D1 y R2 con el runtime de Vite/cf; los datos locales se aplican con `pnpm exec cf d1 migrations apply 8e44d025-71df-436e-bfe0-aa65f969b6c0 --local`.

## Estado actual

- `cometa-site` desplegado en `cometapp.org` y `www.cometapp.org` (incluye `/privacy/` y `/terms/`).
- `cometa-app` desplegado en `app.cometapp.org` con D1 migrada, bucket `cometa-media` y OAuth de GitHub y Google configurados (Google en estado En producción).
- Secretos guardados solo en `cloud/app/.deploy.env` (ignorado por git, permisos 600); las variables OAuth reales no están en el repo.
- Probado en producción: login real con Google y GitHub, flujo de dispositivo, subida, manifiesto, `Range`, cabina en vivo y borrado de cuenta. Las cuentas de prueba se eliminaron al terminar.
- Migración `0003_user_identities.sql`: una cuenta puede tener identidades de Google y GitHub cuando comparten email verificado; al borrar la cuenta se eliminan también las identidades.
- Endurecimiento aplicado tras la auditoría: migración `0002_quota_integrity.sql` (reservas de bytes multiparte y contadores de rate limit), validación de longitud real con `FixedLengthStream` + tamaño real de R2, token de dispositivo generado solo en el poll, MIME correcto de miniaturas, `HEAD /api/health`, rate limit por IP en auth/dispositivo, HTTPS forzado y HSTS en la zona, y vida de 7 días por defecto de R2 para multipart incompletos.

## Notas

- **Cuota**: 1 GiB por usuario y 10,2 GB en total (`src/util.ts`). El nivel gratuito de R2 da 10 GB/mes, 1 M de operaciones Class A y 10 M Class B (la cuenta tiene Workers Paid y R2 activados; el uso dentro del nivel incluido no genera cargos).
- **Cabina en vivo**: la app hace `POST /api/ingest/live` cada 3 s (escrituras D1); el navegador consulta `GET /api/live` cada 3 s. En el nivel gratuito de D1 (100 000 escrituras/día) da para muchas horas de vuelo compartido, pero conviene vigilarlo si crece el uso.
- **Assets estáticos**: `scripts/assets.mjs` copia la web pública (`site/` + imágenes/fuentes) y el SPA del panel (`crates/cometa/assets/web`) para que local y nube compartan interfaz.
- **Privacidad**: R2 es privado; todos los objetos van bajo `u/<uid>/`. Las rutas de archivo se validan con lista blanca estricta en `src/sync.ts`.
- **OAuth y pruebas**: sin credenciales de Google/GitHub no se puede probar el login real; el flujo de dispositivo está cubierto por las pruebas locales con `/auth/dev`.
