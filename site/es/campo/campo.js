'use strict';

const $ = id => document.getElementById(id);
const player = $('player');
const video = player.querySelector('video');
const reviewTime = 128;
let playing = false;

$('watch').addEventListener('click', event => {
  if (typeof player.showModal !== 'function' || event.metaKey || event.ctrlKey || event.shiftKey) return;
  event.preventDefault();
  if (playing) $('run').click();
  player.showModal();
  video.play().catch(() => { /* Keep native controls available if playback requires a second tap. */ });
});
$('close').addEventListener('click', () => player.close());
player.addEventListener('click', e => {
  if (e.target === player) player.close();
});
player.addEventListener('close', () => {
  video.pause();
  $('watch').focus({ preventScroll: true });
});

const clock = seconds => [Math.floor(seconds / 60), seconds % 60]
  .map(value => String(value).padStart(2, '0')).join(':');
const decimal = n => n.toFixed(1).replace('.', ',');
const pathData = points => 'M' + points.map(p => p.join(' ')).join('L');

// EPSG:3857 bounds of baix-camp.webp (IGN PNOA, GetMap). The CSV stores WGS84.
function project({lat, lon}) {
  const x = 6378137 * lon * Math.PI / 180;
  const y = 6378137 * Math.asinh(Math.tan(lat * Math.PI / 180));
  return [(x - 119218.240) / (120080.816 - 119218.240) * 1920,
          (5027431.129 - y) / (5027431.129 - 5026945.930) * 1080];
}
function initialise(csv) {
  const rows = csv.trim().split(/\r?\n/).slice(1).map(line => {
    const [ts,lat,lon,height,battery,speed] = line.split(',').map(Number);
    return {ts,lat,lon,height,battery,speed};
  });
  const last = rows.length - 1;
  if (last !== 232 || rows.some((r,i) => r.ts !== rows[0].ts + i || !Object.values(r).every(Number.isFinite))) {
    throw Error('Datos de vuelo incompletos');
  }
  const route = rows.map(project);
  const trace = pathData(route);
  for (const id of ['line','shadow']) $(id).setAttribute('d',trace);
  $('a').setAttribute('transform','translate('+route[0]+')');
  $('b').setAttribute('transform','translate('+route[last]+')');
  const profile = pathData(rows.map((r,i) => [i * 4, 59 - 1.86 * r.height]));
  $('stroke').setAttribute('d', profile);
  $('surface').setAttribute('d', profile+'L928 60H0Z');

  const slider = $('seek');
  const rates = [1, 2, 4, 8, 16];
  let speed = 4;
  let elapsed = reviewTime;
  let previous = 0;
  let animation;
  function show(t) {
    elapsed = Math.max(0, Math.min(t, last));
    const i = Math.floor(elapsed);
    const r = rows[i];
    const [x,y] = route[i];
    const [nx,ny] = route[Math.min(last,i+1)];
    const f = elapsed-i;
    const pos = [x+(nx-x)*f,y+(ny-y)*f];
    const angle = Math.atan2(ny-y,nx-x)*180/Math.PI+90;
    $('drone').setAttribute('transform','translate('+pos+') rotate('+angle+')');
    $('travelled').setAttribute('d',pathData([...route.slice(0,i+1),pos]));
    $('time').textContent = clock(i);
    $('alt').textContent = decimal(r.height)+' m';
    $('battery').textContent = r.battery+' %';
    $('speed').textContent = decimal(r.speed)+' m/s';
    $('coords').textContent = r.lat.toFixed(6)+'° N  '+r.lon.toFixed(6)+'° E';
    slider.value = i;
    slider.setAttribute('aria-valuetext',clock(i)+' de '+clock(last));
    slider.parentElement.style.setProperty('--progress', elapsed / last * 100+'%');
  }
  function tick(now) {
    if (!playing) return;
    show(elapsed + (now-previous)/1000 * speed);
    previous = now;
    if (elapsed === last) pause();
    else animation = requestAnimationFrame(tick);
  }
  function pause() {
    cancelAnimationFrame(animation);
    playing = false;
    $('run').querySelector('use').setAttribute('href','#play');
    $('run').setAttribute('aria-label','Reproducir recorrido');
  }
  $('run').addEventListener('click', () => {
    if (playing) return pause();
    if (elapsed >= last) show(0);
    playing = true;
    $('run').querySelector('use').setAttribute('href','#pause');
    $('run').setAttribute('aria-label','Pausar recorrido');
    previous = performance.now();
    animation = requestAnimationFrame(tick);
  });
  $('rate').addEventListener('click', () => {
    speed = rates[(rates.indexOf(speed)+1)%rates.length];
    $('rate').textContent = speed+'×';
    $('rate').setAttribute('aria-label','Cambiar velocidad de reproducción, '+speed+'×');
  });
  $('reset').addEventListener('click', () => { pause(); show(reviewTime); });
  slider.addEventListener('input', () => { pause(); show(+slider.value); });
  document.addEventListener('visibilitychange', () => { if (document.hidden) pause(); });
  for (const id of ['run','reset','rate','seek']) $(id).disabled = false;
  show(reviewTime);
}
fetch('BC-01.csv').then(response => {
  if (!response.ok) throw Error(response.statusText);
  return response.text();
}).then(initialise).catch(() => { $('issue').hidden = false; });
