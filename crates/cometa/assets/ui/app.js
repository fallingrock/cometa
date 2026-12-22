const __vite__mapDeps=(i,m=__vite__mapDeps,d=(m.f||(m.f=["./Connect.js","./layout.js","./controls.js","./Maps.js","./mode.js","./Pin.js","./marks.js","./route.js","./preload-helper.js","./Flights.js","./Vision.js","./Autopilot.js","./Assistant.js","./Settings.js"])))=>i.map(i=>d[i]);
import{A as e,D as t,M as n,S as r,b as i,c as a,f as o,g as s,j as c,k as l,l as u,m as d,n as f,p,s as m,u as h,v as g,w as _,x as v,y}from"./layout.js";import{_ as b,d as x,f as S,g as C,h as ee,l as te,m as w,p as ne,s as T,t as E,u as D}from"./controls.js";import{a as re,n as O,r as ie,t as ae}from"./marks.js";import{t as k}from"./Num.js";import{t as A}from"./preload-helper.js";(function(){let e=document.createElement(`link`).relList;if(e&&e.supports&&e.supports(`modulepreload`))return;for(let e of document.querySelectorAll(`link[rel="modulepreload"]`))t(e);new MutationObserver(e=>{for(let n of e)if(n.type===`childList`)for(let e of n.addedNodes)e.tagName===`LINK`&&e.rel===`modulepreload`&&t(e)}).observe(document,{childList:!0,subtree:!0});function t(e){var t;if(e.ep)return;e.ep=!0;let n=(t={},e.integrity&&(t.integrity=e.integrity),e.referrerPolicy&&(t.referrerPolicy=e.referrerPolicy),t.credentials=e.crossOrigin===`use-credentials`?`include`:e.crossOrigin===`anonymous`?`omit`:`same-origin`,t);fetch(e.href,n)}})();var oe={ok:`circle-check`,info:`info`,warn:`triangle-alert`,danger:`octagon-alert`,idle:`info`};function se({notice:e}){let t=e.tone===`danger`||e.tone===`warn`;return h(`div`,{role:e.tone===`danger`?`alert`:`status`,class:d(`cut cut-8 flex min-h-12 items-center gap-3.5 px-4.5 py-2`,e.tone===`danger`&&`bg-red-solid text-paper`,e.tone===`warn`&&`bg-amber text-ink`,!t&&`edge bg-plate`),children:[h(a,{name:oe[e.tone],class:t?void 0:m[e.tone]}),h(`p`,{class:`min-w-0 text-balance`,children:[h(`strong`,{class:`font-semibold`,children:e.title}),e.detail&&h(`span`,{class:d(`ml-3`,!t&&`text-paper-2`),children:e.detail})]})]})}function ce({notice:e}){return h(`div`,{role:`status`,class:`cut cut-8 edge flex min-h-10 items-center gap-3 bg-plate py-1.5 pr-4 pl-4.5 text-sm`,children:[h(`span`,{class:d(`size-1.75 shrink-0 rotate-45`,f[e.tone]),"aria-hidden":`true`}),h(`p`,{class:`min-w-0`,children:[h(`strong`,{class:`font-medium`,children:e.title}),e.detail&&h(`span`,{class:`ml-2.5 text-paper-2`,children:e.detail})]})]})}function le({class:e}){let{main:t,second:n,toasts:r}=C(`alerts`).value;return h(`div`,{class:d(`pointer-events-none absolute z-30 grid justify-items-center gap-2`,e),"aria-live":`polite`,children:[t&&h(se,{notice:t}),n&&h(ce,{notice:n}),r.map(e=>h(ce,{notice:e},e.id))]})}function ue(){let e=C(`confirm`).value;if(!e)return null;let t=t=>T(`confirm`,{id:e.id,yes:t});return h(O,{title:e.title,actions:h(c,{children:[h(E,{autofocus:!0,onClick:()=>t(!1),children:e.no}),h(E,{kind:e.tone===`danger`?`danger`:`primary`,disabled:e.keyCheck===`waiting`,onClick:()=>t(!0),children:e.yes})]}),children:[e.body&&h(`p`,{children:e.body}),e.points.length>0&&h(`ul`,{class:`grid gap-2`,children:e.points.map(e=>h(`li`,{class:`flex gap-3`,children:[h(`span`,{class:`mt-2 size-1.75 shrink-0 rotate-45 bg-paper-3`,"aria-hidden":`true`}),e]},e))}),e.keyCheck&&h(`p`,{class:`flex items-center gap-3 font-medium text-paper`,children:[h(a,{name:e.keyCheck===`done`?`circle-check`:`keyboard`}),e.keyCheck===`done`?i(`Teclado comprobado`):i(`Pulsa T para comprobar que el teclado responde`)]})]},e.id)}var de=`#version 300 es
out vec2 uv;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  uv = vec2(p.x, 1. - p.y);
  gl_Position = vec4(p * 2. - 1., 0, 1);
}`,et=`#version 300 es
precision mediump float;
in vec2 uv;
uniform sampler2D picture;
out vec4 color;
void main() { color = vec4(texture(picture, uv).rgb, 1); }`;function tt(e,t,n){let r=e.createProgram();for(let[i,a]of[[e.VERTEX_SHADER,t],[e.FRAGMENT_SHADER,n]]){let t=e.createShader(i);if(!t)throw Error(`WebGL`);if(e.shaderSource(t,a),e.compileShader(t),!e.getShaderParameter(t,e.COMPILE_STATUS))throw Error(e.getShaderInfoLog(t)??`WebGL`);e.attachShader(r,t)}return e.linkProgram(r),r}var nt=new Map;function rt(e,t,n){let r=nt.get(e)??new Map;nt.set(e,r),n?r.set(t,n):r.delete(t);let[i,a]=[...r.values()].reduce((e,t)=>t[0]>e[0]?t:e,[0,0]);w({t:`see`,ch:e,w:i,h:a})}function it(e,t,n){let r=e.getContext(`webgl2`,{alpha:!1,antialias:!1,depth:!1,desynchronized:!0});if(!r)throw Error(`WebGL`);let i=tt(r,de,et),a=0,o=0;r.useProgram(i),r.bindTexture(r.TEXTURE_2D,r.createTexture());for(let[e,t]of[[r.TEXTURE_MIN_FILTER,r.LINEAR],[r.TEXTURE_MAG_FILTER,r.LINEAR],[r.TEXTURE_WRAP_S,r.CLAMP_TO_EDGE],[r.TEXTURE_WRAP_T,r.CLAMP_TO_EDGE]])r.texParameteri(r.TEXTURE_2D,e,t);r.pixelStorei(r.UNPACK_ALIGNMENT,1);let s=()=>{let n=e=>Math.round(e*devicePixelRatio);rt(t,e,[n(e.clientWidth),n(e.clientHeight)])},c=new ResizeObserver(s);c.observe(e);let l=x.subscribe(e=>e&&s()),u=S(i=>{let s=new DataView(i,0,12);if(s.getUint8(8)!==t)return;let c=s.getUint16(4,!0),l=s.getUint16(6,!0),u=new Uint8Array(i,12);c!==a||l!==o?(a=e.width=c,o=e.height=l,r.viewport(0,0,c,l),r.texImage2D(r.TEXTURE_2D,0,r.RGB8,c,l,0,r.RGB,r.UNSIGNED_BYTE,u),n(c,l)):r.texSubImage2D(r.TEXTURE_2D,0,0,0,c,l,r.RGB,r.UNSIGNED_BYTE,u),r.drawArrays(r.TRIANGLES,0,3),r.flush(),w({t:`ack`,ch:t,seq:s.getUint32(0,!0)})});return()=>{u(),l(),c.disconnect(),rt(t,e)}}var at=2.9;function ot(e){switch(e){case 0:return i(`N`);case 45:return i(`NE`);case 90:return i(`E`);case 135:return i(`SE`);case 180:return i(`S`);case 225:return i(`SO`);case 270:return i(`O`);case 315:return i(`NO`)}}var st=e=>e%30==0&&!ot(e);function ct(){let e=[];for(let t=-70;t<=432;t+=5){let n=(t%360+360)%360,r=t*at,i=ot(n);i||st(n)?e.push(h(`text`,{x:r,y:31,"text-anchor":`middle`,class:i?`fill-paper font-semibold text-xs`:`fill-paper-2 font-medium text-xs`,children:i??n},t)):[5,355].some(e=>st((n+e)%360))||e.push(h(`path`,{d:`M${r} 23v${n%10?5:8}`,stroke:`var(--color-paper-3)`},t))}return h(c,{children:e})}function lt(){let e=C(`motion`),t=v(()=>`translate(${-(e.value.heading??0)*at} 0)`),n=v(()=>{let t=e.value.heading;return t==null?s(null):`${s((Math.round(t)%360+360)%360)}°`}),r=v(()=>e.value.heading!=null);return h(`div`,{class:`cut cut-8 edge h-13 w-98 shrink-0 bg-plate compact:w-60`,role:`img`,"aria-label":`${i(`Rumbo`)} ${n}`,children:[r.value&&h(`div`,{class:`tape absolute inset-0 overflow-hidden`,children:h(`svg`,{class:`absolute top-0 left-1/2 h-full w-px overflow-visible`,"aria-hidden":`true`,children:h(`g`,{transform:t,children:h(ct,{})})})}),h(`div`,{class:`absolute inset-0 flex items-center justify-center`,children:h(k,{value:n.value,class:`text-d2`})}),h(`svg`,{class:`absolute bottom-0 left-1/2 -translate-x-1/2`,width:`10`,height:`9`,"aria-hidden":`true`,children:h(`path`,{d:`M5 0l5 9H0z`,fill:`var(--color-flare)`})})]})}var ut=5.4,dt=`M-170 0H-60M60 0H170`,en=[-40,-30,-20,-10,10,20,30,40].map(e=>`M-80 ${-e*ut}h46M34 ${-e*ut}h46`).join(``),tn=`M-36 0h18L0 14 18 0h18`;function nn(){let e=C(`motion`),t=v(()=>e.value.roll!=null&&e.value.pitch!=null),n=v(()=>{let{roll:t,pitch:n}=e.value;return`rotate(${-(t??0)}) translate(0 ${(n??0)*ut})`});return t.value?h(`svg`,{class:`pointer-events-none absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 compact:scale-80`,width:`360`,height:`300`,viewBox:`-180 -150 360 300`,fill:`none`,"aria-hidden":`true`,children:[h(`clipPath`,{id:`ladder`,children:h(`rect`,{x:`-180`,y:`-120`,width:`360`,height:`240`})}),h(`g`,{"clip-path":`url(#ladder)`,children:h(`g`,{transform:n,children:[h(`path`,{d:dt+en,stroke:`#000`,"stroke-opacity":`.45`,"stroke-width":`4`}),h(`path`,{d:dt,stroke:`#fff`,"stroke-width":`1.75`}),h(`path`,{d:en,stroke:`#fff`,"stroke-width":`1.75`,opacity:`.8`})]})}),h(`path`,{d:tn,stroke:`#000`,"stroke-opacity":`.45`,"stroke-width":`5`}),h(`path`,{d:tn,stroke:`var(--color-flare)`,"stroke-width":`2.5`})]}):null}var rn=176,an=132;function on({wind:e}){return h(`span`,{class:d(`flex items-center gap-1 whitespace-nowrap`,e.tone!==`ok`&&m[e.tone]),children:[e.from!=null&&h(`span`,{style:{transform:`rotate(${e.from+180}deg)`},class:`flex`,children:h(a,{name:`navigation-2`,size:13})}),h(`span`,{class:`sr-only`,children:i(`Viento`)}),e.text]})}function sn(){let e=C(`mini`).value,{wind:t,zone:n}=C(`around`).value;if(!e&&!t&&!n)return null;let r=e?.lost?{text:e.lost,tone:`warn`}:n;return h(`figure`,{"aria-label":i(`Mapa`),class:d(`cut edge w-44 bg-plate compact:w-36`,e&&`h-33 compact:h-27`),children:[e&&h(ln,{map:e}),r&&h(`p`,{title:r.text,class:d(`relative max-w-[calc(100%-20px)] truncate bg-night px-1.5 font-semibold text-xs`,e?`w-max`:`max-w-full py-1.5`,r.tone===`ok`?`text-paper-2`:m[r.tone]),children:r.text}),t&&h(`p`,{class:d(`bg-night pr-2.5 pl-1.5 font-medium text-xs`,e?`absolute right-0 bottom-0`:`relative py-1.5`),children:h(on,{wind:t})})]})}var cn=e=>e.map(([e,t])=>`${e*rn},${t*an}`).join(` `);function ln({map:e}){let{ground:t,marks:n}=e,r=n.find(e=>e.kind===`pilot`),a=n.find(e=>e.kind===`drone`||e.kind===`last`);return h(c,{children:[t&&h(`img`,{src:t.src,alt:``,class:`absolute max-w-none brightness-[.82] saturate-[.85]`,style:{left:`${t.x*100}%`,top:`${t.y*100}%`,width:`${t.w*100}%`,height:`${t.h*100}%`}}),h(`svg`,{class:`absolute inset-0 h-full w-full`,viewBox:`0 0 ${rn} ${an}`,"aria-hidden":`true`,children:[e.route.length>1&&h(`polyline`,{points:cn(e.route),fill:`none`,stroke:`var(--color-paper)`,"stroke-width":`1.5`,"stroke-dasharray":`4 3`}),e.trail.length>1&&h(`polyline`,{points:cn(e.trail),fill:`none`,stroke:`var(--color-flare)`,"stroke-width":`2.5`}),r&&a&&h(`polyline`,{points:cn([[r.x,r.y],[a.x,a.y]]),stroke:`var(--color-ice)`,"stroke-width":`1`}),n.map(e=>h(un,{mark:e},`${e.kind}${e.x}${e.y}`))]}),h(`span`,{class:`absolute top-0 right-0 bg-night px-1.5 font-semibold text-xs`,children:i(`N`)}),e.scale&&h(`span`,{class:`absolute bottom-0 left-0 w-3/16 whitespace-nowrap border-paper border-b-2 text-xs [text-shadow:0_0_3px_#000,0_0_3px_#000]`,children:e.scale}),e.note&&h(`p`,{class:`absolute inset-x-3 top-1/2 -translate-y-1/2 text-center text-paper-2 text-xs`,children:e.note})]})}function un({mark:{kind:e,x:t,y:n,turn:r,label:i,stale:a}}){return h(`g`,{transform:`translate(${t*rn} ${n*an})`,opacity:a?.55:1,children:[h(`g`,{transform:`rotate(${r??0})`,children:h(ae,{kind:e})}),i&&h(`text`,{x:t>.5?-9:9,y:`4`,"text-anchor":t>.5?`end`:`start`,class:`fill-paper text-xs`,stroke:`#000`,"stroke-width":`3`,"paint-order":`stroke`,children:i})]})}function dn(){let e=C(`practice`).value;return e?.paused?h(O,{title:i(`En pausa`),actions:h(E,{kind:`quiet`,icon:`log-out`,class:`-ml-2 mr-auto`,onClick:()=>T(`sim.exit`),children:i(`Salir del simulador`)}),children:[h(`p`,{children:e.scene}),h(`div`,{class:`grid grid-cols-2 gap-2 text-paper tight:grid-cols-1`,children:[h(E,{kind:`primary`,icon:`play`,class:`col-span-full h-14 text-md`,autofocus:!0,onClick:()=>T(`sim.resume`),children:i(`Continuar`)}),e.clip?h(E,{icon:`gamepad-2`,class:`col-span-full`,onClick:()=>T(`sim.fpv`),children:i(`Volver al simulador`)}):h(c,{children:[h(E,{icon:`rotate-ccw`,onClick:()=>T(`sim.restart`),children:i(`Empezar de nuevo`)}),h(E,{icon:`plane-takeoff`,onClick:()=>T(`sim.landed`),children:i(`Empezar en tierra`)}),h(E,{icon:`locate`,onClick:()=>T(`sim.clearing`),children:i(`Volver al claro`)}),h(E,{icon:`scan-eye`,onClick:()=>T(`sim.clips`),children:i(`Ejemplos de visión`)}),h(E,{icon:`settings-2`,class:`col-span-full`,onClick:()=>T(`page`,{to:`connect`,at:`sim`}),children:i(`Dron y ajustes`)})]})]})]}):null}function er(){let e=C(`practice`).value;if(!e)return null;let{clip:t,lesson:n,drill:r,crashed:a}=e;return a?h(tr,{label:i(`El dron ha chocado`),children:[h(`strong`,{class:`min-w-0 flex-1 truncate pl-3 font-semibold`,children:i(`El dron ha chocado`)}),h(E,{kind:`primary`,icon:`locate`,onClick:()=>T(`sim.clearing`),children:i(`Volver al claro`)})]}):t?h(tr,{label:i(`Vídeo de ejemplo`),children:[h(E,{kind:`quiet`,icon:t.paused?`play`:`pause`,label:t.paused?i(`Reproducir`):i(`Pausar`),onClick:()=>T(`clip.pause`,{on:!t.paused})}),t.chapters.map((e,n)=>h(`button`,{type:`button`,"aria-current":n===t.chapter?`true`:void 0,onClick:()=>T(`clip.chapter`,{to:n}),class:d(`h-11 min-w-0 truncate border-b-2 px-3 font-medium text-sm`,n===t.chapter?`border-flare text-paper`:`border-transparent text-paper-2 hover:text-paper`),children:e},e)),h(`span`,{class:`mr-auto whitespace-nowrap pl-1 text-paper-2 text-sm tabular-nums`,children:[p(t.at),t.length!=null&&` / ${p(t.length)}`]}),h(E,{onClick:()=>T(`sim.fpv`),children:i(`Volver al simulador`)})]}):n?h(tr,{label:n.title,children:[h(`p`,{class:`min-w-0 flex-1 pl-3`,children:[h(`strong`,{class:`block truncate font-semibold`,children:n.title}),h(`span`,{class:`block truncate text-paper-2 text-sm`,children:[h(`span`,{class:m[n.tone],children:n.status}),` `,n.detail]})]}),n.state===`ready`&&h(E,{kind:`quiet`,onClick:()=>T(`lesson.cancel`),children:i(`Cancelar`)}),n.state===`ready`&&n.start&&h(E,{kind:`primary`,icon:`play`,"aria-disabled":!n.start.can,title:n.start.why??void 0,onClick:()=>T(`lesson.start`),children:n.start.label}),n.state===`running`&&h(c,{children:[h(E,{kind:`quiet`,onClick:()=>T(`lesson.lose`),children:i(`Simular pérdida`)}),h(E,{icon:`hand`,onClick:()=>T(`lesson.stop`),children:i(`Tomar el mando`)})]}),n.state===`ended`&&h(c,{children:[h(E,{kind:`quiet`,onClick:()=>T(`lesson.close`),children:i(`Cerrar`)}),h(E,{icon:`play`,onClick:()=>T(`lesson.review`),children:i(`Repasar`)})]})]}):r?h(tr,{label:r.label,children:[h(`div`,{class:`grid min-w-0 flex-1 gap-2 px-3 py-1`,children:[h(`p`,{class:`flex items-baseline justify-between gap-4`,children:[h(`strong`,{class:`truncate font-semibold`,children:r.label}),h(`span`,{class:`whitespace-nowrap text-paper-2 text-sm tabular-nums`,children:r.detail})]}),h(`div`,{class:`grid grid-cols-3 gap-1`,"aria-hidden":`true`,children:[0,1,2].map(e=>h(`span`,{class:`h-1 bg-plate-3`,children:h(`span`,{class:d(`block h-full`,e<r.step?`bg-mint`:`bg-paper`),style:{width:`${Math.min(1,Math.max(0,r.progress*3-e))*100}%`}})},e))})]}),h(`span`,{class:`w-12 text-right font-medium tabular-nums`,children:r.time}),h(E,{kind:`quiet`,onClick:()=>T(`drill.close`),children:r.done?i(`Cerrar`):i(`Cancelar`)})]}):null}function tr({label:e,children:t}){return h(`section`,{"aria-label":e,class:`cut edge absolute bottom-14 left-1/2 z-10 flex w-[min(620px,calc(100vw-440px))] min-w-100 -translate-x-1/2 items-center gap-2 bg-plate p-2 compact:bottom-11`,children:t})}var nr=[`button`,`input`,`select`,`textarea`].map(e=>`${e}:not(:disabled)`).concat(`summary`,`a[href]`,`[tabindex="0"]`).join();function rr(e){return e instanceof HTMLTextAreaElement||e instanceof HTMLInputElement&&![`range`,`checkbox`,`radio`,`button`].includes(e.type)||e instanceof HTMLSelectElement}function ir(){let e=document.activeElement;return rr(e)?(e.blur(),!0):re()}function ar(e,t,n){let r=n===`left`||n===`right`,i=-1,a=1/0;return t.forEach((t,o)=>{let s={left:e.left-t.right,right:t.left-e.right,up:e.top-t.bottom,down:t.top-e.bottom,ok:-1e9,back:-1e9}[n];if(s<-4)return;let c=r?Math.max(0,t.top-e.bottom,e.top-t.bottom):Math.max(0,t.left-e.right,e.left-t.right),l=Math.max(0,s)+c*3;l<a&&(a=l,i=o)}),i}function or(e){return((e.classList.contains(`sr-only`)?e.closest(`label`):null)??e).getBoundingClientRect()}function sr(e,t){if(e instanceof HTMLInputElement&&e.type===`range`){let n=Number(e.dataset.steps??1);t>0?e.stepUp(n):e.stepDown(n)}else if(e instanceof HTMLSelectElement){let n=e.selectedIndex+t;for(;e.options[n]?.disabled;)n+=t;if(!e.options[n])return!0;e.selectedIndex=n}else return!1;return function(e){for(let t of[`input`,`change`])e.dispatchEvent(new Event(t,{bubbles:!0}))}(e),!0}function cr(e){document.documentElement.classList.add(`pad`);let t=new CustomEvent(`nav`,{detail:e,bubbles:!0,cancelable:!0});if(document.activeElement&&!document.activeElement.dispatchEvent(t))return;if(e===`back`){if(ir())return;for(let e of[!0,!1])w({t:`key`,k:`Escape`,d:e});return}let n=[...([...document.querySelectorAll(`dialog[open]`)].at(-1)??document).querySelectorAll(nr)].filter(e=>{let{width:t,height:n}=or(e);return t&&n&&(e.tagName===`SUMMARY`||!e.closest(`details:not([open])`))}),r=n.find(e=>e===document.activeElement);if(!r){(n.find(e=>e.closest(`main, dialog`))??n[0])?.focus();return}if(e===`ok`){r.click();return}if((e===`left`||e===`right`)&&sr(r,e===`right`?1:-1))return;let i=n.filter(e=>e!==r),a=i[ar(or(r),i.map(or),e)];if(a)a.focus();else if(e===`up`||e===`down`){let t=r.closest(`.overflow-y-auto`)??document.querySelector(`main .overflow-y-auto`);t?.scrollBy({top:t.clientHeight*(e===`up`?-.6:.6)})}}var j=new Set,M=_(!1),lr=50;function N(){w({t:`hb`,down:[...j],focus:document.hasFocus(),typing:rr(document.activeElement),force:M.value})}function ur(){j.clear(),M.value=!1,N()}var dr=`cut edge absolute top-24 w-26 bg-plate compact:top-19 compact:w-23`,ei=`group relative flex h-17 w-full flex-col items-center justify-center gap-1.5 px-2 text-center font-medium text-sm leading-[1.15] transition-colors compact:h-14 compact:gap-1 compact:text-xs`,ti=`before:absolute before:inset-x-3.5 before:top-0 before:h-px before:bg-line`;function P({act:e,icon:t,glyph:n,order:r,args:i,look:o=`plain`,rule:s=!0,pressed:c}){let l={plain:d(`text-paper hover:bg-plate-2 active:bg-plate-3`,s&&ti),primary:`bg-paper font-semibold text-ink hover:bg-paper-2`,warn:`bg-amber font-semibold text-ink hover:brightness-110`,danger:`bg-red-solid font-semibold text-paper hover:brightness-110`};return h(`button`,{type:`button`,"aria-disabled":!e.can,"aria-pressed":c,title:e.why??void 0,onClick:()=>T(r,i),class:d(ei,e.can?l[o]:d(`text-paper-3 hover:bg-plate-2`,o===`plain`&&s&&ti),!e.can&&o!==`plain`&&`bg-plate-2`),children:[n??(t&&h(a,{name:t,size:22,class:`compact:size-4.5`})),h(`span`,{class:`max-w-full text-balance`,children:e.label})]})}function ni({act:e}){let t=C(`hold`).value,n=e=>{e.currentTarget.setPointerCapture(e.pointerId),M.value=!0},r=()=>{M.value=!1};return h(`button`,{type:`button`,"aria-disabled":!e.can,title:e.why??void 0,onPointerDown:n,onPointerUp:r,onPointerCancel:r,onLostPointerCapture:r,onContextMenu:e=>e.preventDefault(),class:d(ei,ti,`touch-none overflow-hidden`,e.can?`text-red hover:bg-plate-2`:`text-paper-3`),children:[h(`span`,{class:`absolute inset-x-0 bottom-0 bg-red-solid`,style:{height:`${t*100}%`},"aria-hidden":`true`}),h(a,{name:`octagon-alert`,size:22,class:d(`relative compact:size-4.5`,t>0&&`text-paper`)}),h(`span`,{class:d(`relative text-balance`,t>0&&`text-paper`),children:t>0?i(`Sigue pulsando`):e.label})]})}function ri(){let{safe:e,main:t,arm:n,home:r,force:a,input:o}=C(`deck`).value;if(!e&&!t&&!n&&!r&&!a&&!o)return null;let s=t??n;return h(`div`,{class:`absolute top-0 left-3`,children:[h(`div`,{class:d(dr,`left-0`),role:`toolbar`,"aria-label":i(`Vuelo`),children:[e&&h(P,{act:e,order:`safe`,args:{on:!e.on},icon:e.on?`lock`:`lock-open`,pressed:e.on,rule:!1}),t&&h(P,{act:t,order:`main`,args:{does:t.does},icon:t.does===`land`?`plane-landing`:`plane-takeoff`,look:t.kind}),n&&h(P,{act:n,order:`arm`,args:{on:!n.on},icon:`power`,look:t?`plain`:`primary`,rule:!1}),r&&h(P,{act:r,order:`home`,icon:`house`,rule:!t}),o&&h(P,{act:o,order:`input`,args:{to:o.now===`pad`?`keys`:`pad`},icon:o.now===`pad`?`gamepad-2`:`keyboard`}),a&&h(ni,{act:a})]}),s&&!s.can&&s.why&&h(`p`,{class:d(`cut cut-8 absolute left-28 flex w-60 items-center bg-plate px-4 py-2.5 text-paper-2 text-sm compact:left-25 compact:w-52`,e?`top-48 compact:top-33`:`top-31 compact:top-20`),children:s.why})]})}function ii({on:e}){return h(`span`,{class:d(`my-0.5 flex h-5.5 w-5.5 items-center justify-center rounded-full border-2 border-paper`,e&&`bg-red-solid`),"aria-hidden":`true`,children:h(`span`,{class:e?`h-2 w-2 bg-paper`:`h-3.5 w-3.5 rounded-full bg-red-solid`})})}var ai=10,oi=-90,si=118;function ci({can:e,target:n}){let a=C(`motion`).value.gimbal,c=r(null),l=t(null),u=c.value??n,f=c.value??a??n,p=e=>o(ai-e,0,100)/100*si,m=e=>{let t=l.current?.getBoundingClientRect();if(!t)return;let n=o((e.clientY-t.top-8)/(t.height-16),0,1);c.value=Math.round(ai-n*100)};return h(`div`,{class:`flex flex-col items-center gap-1 border-line border-t pt-3 pb-2`,children:[h(k,{value:`${s(f)}°`,class:`text-d1`}),h(`div`,{ref:l,class:d(`h-33 w-full touch-none compact:h-24`,!e&&`opacity-40`),role:`slider`,"aria-label":i(`Cámara`),"aria-valuemin":oi,"aria-valuemax":ai,"aria-valuenow":Math.round(f),"aria-disabled":!e,tabIndex:-1,onPointerDown:e=>{e.currentTarget.setPointerCapture(e.pointerId),m(e)},onPointerMove:e=>c.value!=null&&m(e),onLostPointerCapture:()=>{c.value!=null&&T(`gimbal`,{target:c.value}),c.value=null},children:h(`svg`,{class:`h-full w-full`,viewBox:`0 -8 104 134`,"aria-hidden":`true`,children:[h(`path`,{d:`M44 0V${si}`,stroke:`var(--color-line-2)`,"stroke-width":`2`}),h(`path`,{d:`M44 ${p(0)}V${p(f)}`,stroke:`var(--color-paper)`,"stroke-width":`2`}),[0,30,60,90].map(e=>h(`g`,{children:[h(`path`,{d:`M54 ${p(-e)}h8`,stroke:`var(--color-paper-3)`}),h(`text`,{x:`67`,y:p(-e)+4,class:`fill-paper-3 text-xs`,children:e})]},e)),Math.abs(u-f)>2&&h(`path`,{d:`M34 ${p(u)}h20`,stroke:`var(--color-paper-2)`}),h(`rect`,{x:`32`,y:p(f)-7,width:`24`,height:`14`,fill:`var(--color-paper)`})]})})]})}function li(){let{photo:e,record:t,capture:n,stream:r,vision:a,gimbal:o}=C(`deck`).value;return!e&&!t&&!n&&!r&&!a&&!o?null:h(`div`,{class:d(dr,`right-3`),role:`toolbar`,"aria-label":i(`Cámara`),children:[t&&h(P,{act:t.on?{...t,label:p(t.since)}:t,order:`record`,args:{on:!t.on},glyph:h(ii,{on:t.on}),pressed:t.on,rule:!1}),e&&h(P,{act:e,order:`photo`,icon:`camera`,rule:!!t}),a&&h(P,{act:a,order:`vision`,args:{on:!a.on},icon:a.on?`scan-eye`:`scan`,pressed:a.on}),n&&h(P,{act:n,order:`capture`,icon:`video`,pressed:n.on}),r&&h(P,{act:r,order:`stream`,icon:`radio`,pressed:r.on}),o&&h(ci,{...o})]})}var F=[85,95],ui=[240,265],di=[.25,4500],ea=(e,t)=>[e[0]-t[0],e[1]-t[1],e[2]-t[2]],I=(e,t)=>e[0]*t[0]+e[1]*t[1]+e[2]*t[2],ta=(e,t)=>[e[1]*t[2]-e[2]*t[1],e[2]*t[0]-e[0]*t[2],e[0]*t[1]-e[1]*t[0]],na=e=>{let t=Math.hypot(...e)||1;return[e[0]/t,e[1]/t,e[2]/t]};function ra(e,t,n,r,i){return new Float32Array([e[0],t[0],n[0],r[0],e[1],t[1],n[1],r[1],e[2],t[2],n[2],r[2],i[0],i[1],i[2],i[3]])}var L=(e,t)=>[e[0]*t,e[1]*t,e[2]*t];function ia({at:e,f:t,r:n,u:r,tan:i},a){let[o,s]=di,c=(s+o)/(s-o),l=L(n,1/i),u=L(r,a/i);return ra(l,u,L(t,c),t,[-I(l,e),-I(u,e),-I(t,e)*c-2*s*o/(s-o),-I(t,e)])}function aa(e,t){let n=L(e,300),r=na(L(n,-1)),i=na(ta(r,[0,0,1])),a=ta(i,r),[o,s]=[10,700],c=2/(s-o);return ra(L(i,1/t),L(a,1/t),L(r,c),[0,0,0],[-I(i,n)/t,-I(a,n)/t,-I(r,n)*c-(s+o)/(s-o),1])}var R=(e,t,n)=>e+(t-e)*n,oa=(e,t,n)=>[R(e[0],t[0],n),R(e[1],t[1],n),R(e[2],t[2],n)];function sa(e,t,n){if(n>=1||Math.hypot(...ea(t.at,e.at))>5)return t;let r=Math.max(0,n),i=na(oa(e.f,t.f,r)),a=na(ta(i,oa(e.u,t.u,r))),o=e.walker&&t.walker?t.walker.map((t,n)=>n===2?t:R(e.walker?.[n]??t,t,r)):t.walker;return{at:oa(e.at,t.at,r),f:i,r:a,u:ta(a,i),tan:R(e.tan,t.tan,r),drone:oa(e.drone,t.drone,r),walker:o}}function ca(e,t,n,r){let i=0,a=0;for(let o=0;o<e.length;o+=8){let s=Math.hypot(e[o]-t[0],e[o+1]-t[1]);if(!(s>ui[1])){if(s<=F[1]){for(let t=0;t<8;t++)n[i*8+t]=e[o+t];i++}if(s>=F[0]){for(let t=0;t<8;t++)r[a*8+t]=e[o+t];a++}}}return[i,a]}function la({nx:e,ny:t,cell:n,west:r,south:i,heights:a},o,s){if(e<2||t<2)return 0;let c=Math.min(Math.max((o-r)/n,0),e-1),l=Math.min(Math.max((s-i)/n,0),t-1),u=Math.min(Math.floor(c),e-2),d=Math.min(Math.floor(l),t-2),f=(t,n)=>a[(d+n)*e+u+t];return R(R(f(0,0),f(1,0),c-u),R(f(0,1),f(1,1),c-u),l-d)}function ua(e,t,n,r){let i=Math.max(e,1)*Math.min(Math.max(n,.5),4)*Math.min(Math.max(r,.3),1),a=i*Math.max(t,1)/Math.max(e,1),o=Math.min(1,1920/i,1080/a);i*=o,a*=o;let s=(e,t)=>Math.max(t,Math.round(e/2)*2);return[s(i,320),s(a,180)]}var z=`#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
`,B=`
uniform vec3 u_sun;
vec3 linear(vec3 c) { return pow(clamp(c, 0.0, 1.0), vec3(2.2)); }
vec3 screen(vec3 c) {
  // A soft shoulder keeps sunlit straw from clipping to white.
  c = c * (1.0 + c / 3.2) / (1.0 + c / 1.55);
  return pow(clamp(c * 1.09, 0.0, 1.0), vec3(1.0 / 2.2));
}
vec3 haze(vec3 dir) {
  float towards = max(dot(normalize(dir.xy + 1e-5), normalize(u_sun.xy)), 0.0);
  return mix(linear(vec3(0.76, 0.81, 0.86)), linear(vec3(0.97, 0.87, 0.72)), 0.25 + 0.75 * towards * towards);
}
vec3 fogged(vec3 col, vec3 from_eye) {
  float d = length(from_eye);
  float fog = (1.0 - exp(-d / 1250.0)) * (1.0 - 0.45 * clamp(from_eye.z / 160.0, 0.0, 1.0));
  return mix(col, haze(from_eye), fog);
}
float hash21(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}
float vnoise(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 s = f * f * (3.0 - 2.0 * f);
  float a = hash21(i);
  float b = hash21(i + vec2(1.0, 0.0));
  float c = hash21(i + vec2(0.0, 1.0));
  float d = hash21(i + vec2(1.0, 1.0));
  return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}
`,da=`
uniform sampler2D u_heights;
uniform vec4 u_grid; // west, south, cell
uniform sampler2D u_ortho0;
uniform sampler2D u_ortho1;
uniform sampler2D u_ortho2;
uniform vec4 u_xform[3]; // home u, v; photo widths and heights per metre
uniform vec2 u_edge[3];
uniform vec3 u_mean;

float height(vec2 en) {
  ivec2 size = textureSize(u_heights, 0);
  vec2 g = clamp((en - u_grid.xy) / u_grid.z, vec2(0.0), vec2(size - 1));
  ivec2 i = min(ivec2(floor(g)), size - 2);
  vec2 f = g - vec2(i);
  float a = texelFetch(u_heights, i, 0).r;
  float b = texelFetch(u_heights, i + ivec2(1, 0), 0).r;
  float c = texelFetch(u_heights, i + ivec2(0, 1), 0).r;
  float d = texelFetch(u_heights, i + ivec2(1, 1), 0).r;
  return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
// Coarse to fine: each photo fades into the wider one at its edge.
#define LAYER(tex, n) { \\
  vec2 uv = vec2(u_xform[n].x + en.x * u_xform[n].z, u_xform[n].y - en.y * u_xform[n].w); \\
  vec2 edge = clamp(min(uv, 1.0 - uv) / u_edge[n], 0.0, 1.0); \\
  col = mix(col, texture(tex, uv).rgb, min(edge.x, edge.y)); }
vec3 photo(vec2 en) {
  vec3 col = u_mean;
  LAYER(u_ortho2, 2)
  LAYER(u_ortho1, 1)
  LAYER(u_ortho0, 0)
  return col;
}
`,eo=`
uniform sampler2D u_shadow;
uniform sampler2D u_canopy;
uniform mat4 u_light;
// 1 in the sun, 0 in the shade of a tree.
float lit(vec3 world, float bias, int reach) {
  vec3 p = (u_light * vec4(world, 1.0)).xyz * 0.5 + 0.5;
  if (p.x <= 0.01 || p.x >= 0.99 || p.y <= 0.01 || p.y >= 0.99 || p.z > 1.0) return 1.0;
  vec2 texel = 1.0 / vec2(textureSize(u_shadow, 0));
  float sum = 0.0;
  for (int y = -reach; y <= reach; y++)
    for (int x = -reach; x <= reach; x++)
      sum += p.z - bias <= texture(u_shadow, p.xy + vec2(x, y) * texel * 1.6).r ? 1.0 : 0.0;
  float border = min(min(p.x, 1.0 - p.x), min(p.y, 1.0 - p.y));
  return mix(1.0, sum / float((2 * reach + 1) * (2 * reach + 1)), smoothstep(0.01, 0.06, border));
}
// How much of the sky the crowns above take away.
float canopy(vec2 en) {
  return texture(u_canopy, en / 520.0 + 0.5).r;
}
`,to=`${z}
out vec2 ndc;
void main() {
  ndc = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
  gl_Position = vec4(ndc, 0.0, 1.0);
}`,no=`${z}${B}
in vec2 ndc;
out vec4 color;
uniform vec3 u_eye;
uniform vec3 u_f;
uniform vec3 u_r; // times the tangent of half the field of view
uniform vec3 u_u;
void main() {
  vec3 dir = normalize(u_f + u_r * ndc.x + u_u * ndc.y);
  float up = clamp(dir.z, 0.0, 1.0);
  vec3 zenith = linear(vec3(0.19, 0.40, 0.66));
  vec3 middle = linear(vec3(0.48, 0.66, 0.84));
  vec3 col = mix(middle, zenith, smoothstep(0.08, 0.75, up));
  col = mix(haze(dir), col, smoothstep(-0.02, 0.30, up));
  float s = max(dot(dir, u_sun), 0.0);
  if (up > 0.02) {
    // Broken high clouds on a plane, thinning into the haze.
    vec2 uv = (u_eye.xy + 700.0 * dir.xy / (up + 0.04)) / 720.0;
    mat2 turn = mat2(1.6, -1.2, 1.2, 1.6);
    float cloud = 0.0;
    float weight = 0.53;
    for (int i = 0; i < 4; i++) {
      cloud += weight * vnoise(uv);
      uv = turn * uv;
      weight *= 0.52;
    }
    float cover = smoothstep(0.50, 0.80, cloud) * smoothstep(0.02, 0.26, up);
    vec3 shade = linear(vec3(0.72, 0.74, 0.80));
    vec3 bright = linear(vec3(1.0, 0.95, 0.86));
    col = mix(col, mix(bright, shade, smoothstep(0.62, 0.92, cloud)), cover * 0.82);
  }
  col += vec3(1.0, 0.86, 0.62) * (0.20 * pow(s, 18.0) + 0.55 * pow(s, 300.0) + smoothstep(0.9993, 0.9998, s));
  color = vec4(screen(col), 1.0);
}`,ro=`${z}${da}
layout(location = 0) in vec2 a_xy;
uniform mat4 u_vp;
uniform vec2 u_origin;
out vec3 v_world;
out vec3 v_normal;
void main() {
  vec2 en = u_origin + a_xy;
  float d = max(u_grid.z, 0.5);
  float dx = (height(en + vec2(d, 0.0)) - height(en - vec2(d, 0.0))) / (2.0 * d);
  float dy = (height(en + vec2(0.0, d)) - height(en - vec2(0.0, d))) / (2.0 * d);
  v_world = vec3(en, height(en));
  v_normal = vec3(-dx, -dy, 1.0);
  gl_Position = u_vp * vec4(v_world, 1.0);
}`,io=`${z}${B}${da}${eo}
in vec3 v_world;
in vec3 v_normal;
out vec4 color;
uniform vec3 u_eye;
uniform vec3 u_drone;
uniform vec3 u_walker; // east, north, present
void main() {
  vec2 en = v_world.xy;
  vec3 albedo = linear(photo(en));
  float dist = length(v_world - u_eye);

  // Up close the photo turns to mush: dry grass, earth and pebbles of our own,
  // filtered by their size on screen so the horizon does not shimmer.
  float footprint = max(length(dFdx(en)), length(dFdy(en)));
  float near = 1.0 - smoothstep(0.02, 0.30, footprint);
  if (near > 0.001) {
    float patch_ = vnoise(en * 0.31 + 7.0) - 0.5;
    float clump = vnoise(en * 2.1) - 0.5;
    float grain = vnoise(mat2(8.5, -11.5, 8.5, 11.5) * en) - 0.5;
    float fine = 1.0 - smoothstep(0.018, 0.075, footprint);
    float straw = (vnoise(mat2(34.0, -8.0, 12.0, 21.0) * en) - 0.5) * fine;
    float stone = smoothstep(0.76, 0.94, vnoise(mat2(11.0, -7.0, 7.0, 11.0) * en)) * fine;
    float grass = 1.0 - smoothstep(0.10, 0.32, albedo.g);
    float rough = (0.30 * clump + 0.42 * grain + 0.60 * straw) * (0.45 + 0.55 * grass);
    vec3 tint = vec3(1.0, 0.35, -1.0) * grass * patch_ * 0.34;
    albedo *= max(vec3(0.12), 1.0 + near * (rough + tint + 0.28 * stone));
  }

  // The last few decimetres before touching down.
  float close_ = 1.0 - smoothstep(0.001, 0.006, footprint);
  float grit = close_ > 0.001 ? (vnoise(en * 90.0) + vnoise(en * 260.0) - 1.0) * close_ : 0.0;
  albedo *= 1.0 + 0.5 * grit;

  // The take-off pad, 2.3 m, as the core draws it.
  float home = length(en);
  if (home < 2.3) {
    vec2 a = abs(en);
    bool mark = (home >= 1.85 && home <= 2.05) || (a.x >= 0.55 && a.x <= 0.80 && a.y < 1.0) || (a.x < 0.80 && a.y < 0.12);
    float wear = 0.9 + 0.2 * vnoise(en * 9.0) + 0.3 * grit;
    vec3 pad = linear(mark ? vec3(0.91, 0.90, 0.86) : vec3(0.24, 0.25, 0.27)) * wear;
    albedo = mix(albedo, pad, 1.0 - smoothstep(2.22, 2.30, home));
  }

  vec3 n = normalize(v_normal);
  float sun = max(dot(n, u_sun), 0.0) * lit(v_world, 0.0014, 1);
  float shade = canopy(en);
  vec3 light = vec3(0.47, 0.55, 0.72) * (1.0 - 0.55 * shade) + vec3(0.93, 0.74, 0.47) * sun * (1.0 - 0.4 * shade);

  // The drone's shadow along the sun's ray: the higher, the wider and fainter.
  float agl = max(u_drone.z - v_world.z, 0.0);
  if (agl < 24.0) {
    vec2 under = u_drone.xy - u_sun.xy * (agl / max(u_sun.z, 0.25));
    float radius = 0.20 + 0.06 * agl;
    float dark = 0.66 * exp(-agl / 9.0) * (1.0 - smoothstep(radius * 0.45, radius * 1.5, length(en - under)));
    light *= 1.0 - dark;
  }
  if (u_walker.z > 0.5) {
    vec2 away = normalize(-u_sun.xy);
    vec2 to = en - u_walker.xy;
    float along = dot(to, away);
    float across = dot(to, vec2(-away.y, away.x));
    float d = length(vec2((along - 0.55) / 0.95, across / 0.30));
    light *= 1.0 - 0.5 * (1.0 - smoothstep(0.55, 1.15, d));
  }
  color = vec4(screen(fogged(albedo * light, v_world - u_eye)), 1.0);
}`,ao=`
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_part;
layout(location = 3) in vec4 i_stand; // east, north, base, height
layout(location = 4) in vec4 i_shape; // crown radius, trunk radius, turn, seed
uniform vec2 u_crown; // centre and half height, as fractions of the height
vec3 place(out mat2 turn) {
  float c = cos(i_shape.z);
  float s = sin(i_shape.z);
  turn = mat2(c, s, -s, c);
  float h = i_stand.w;
  vec3 local = a_part.x < 0.5
    ? vec3(a_pos.xy * max(i_shape.y, 0.08), a_pos.z * h)
    : vec3(a_pos.xy * i_shape.x, u_crown.x * h + a_pos.z * u_crown.y * h);
  return vec3(i_stand.xy + turn * local.xy, i_stand.z + local.z);
}
`,oo=`${z}${ao}
uniform mat4 u_vp;
out vec3 v_world;
out vec3 v_normal;
out vec2 v_corner;
flat out float v_part;
out float v_ao;
flat out float v_seed;
uniform vec3 u_eye;
uniform vec4 u_fade; // swaps in between x and y metres, out between z and w
void main() {
  mat2 turn;
  v_world = place(turn);
  // Past the far mesh a tree sinks into the ground: no dotted silhouettes against the sky.
  if (u_fade.w > 200.0) {
    float gone = smoothstep(u_fade.z, u_fade.w, distance(i_stand.xy, u_eye.xy));
    v_world = mix(v_world, vec3(i_stand.xy, i_stand.z), gone);
  }
  v_normal = vec3(turn * a_normal.xy, a_normal.z);
  v_corner = vec2(gl_VertexID & 1, (gl_VertexID >> 1) & 1) * 2.0 - 1.0;
  v_part = a_part.x;
  v_ao = a_part.y;
  v_seed = i_shape.w;
  gl_Position = u_vp * vec4(v_world, 1.0);
}`,so=`${z}${B}${eo}
in vec3 v_world;
in vec3 v_normal;
in vec2 v_corner;
flat in float v_part;
in float v_ao;
flat in float v_seed;
out vec4 color;
uniform vec3 u_eye;
uniform vec3 u_leaf;
uniform vec4 u_fade;

float bayer(vec2 p) {
  ivec2 c = ivec2(mod(floor(p), 4.0));
  int a = ((c.x & 1) ^ (c.y & 1)) * 2 + (c.y & 1);
  int b = (((c.x >> 1) & 1) ^ ((c.y >> 1) & 1)) * 2 + ((c.y >> 1) & 1);
  return (float(a * 4 + b) + 0.5) / 16.0;
}

void main() {
  float dist = length(v_world.xy - u_eye.xy);
  // Near and far mesh take complementary pixels, so the swap has no holes.
  if (u_fade.y > u_fade.x && smoothstep(u_fade.x, u_fade.y, dist) < 1.0 - bayer(gl_FragCoord.xy)) discard;
  if (u_fade.w > u_fade.z && u_fade.w < 200.0 && 1.0 - smoothstep(u_fade.z, u_fade.w, dist) < bayer(gl_FragCoord.xy)) discard;

  float footprint = max(length(dFdx(v_world)), length(dFdy(v_world)));
  vec3 n = normalize(v_normal);
  vec3 eye = normalize(u_eye - v_world);
  vec3 albedo;
  float ndl;
  float open = v_ao;
  if (v_part < 0.5) {
    float ridge = vnoise(vec2(dot(v_world.xy, vec2(18.0, 24.0)), v_world.z * 3.5)) - 0.5;
    float crack = vnoise(vec2(dot(v_world.xy, vec2(43.0, -32.0)), v_world.z * 6.0)) - 0.5;
    albedo = linear(vec3(0.38, 0.29, 0.22)) * (1.0 + 0.88 * ridge + 0.60 * crack);
    ndl = max(dot(n, u_sun), 0.0);
  } else {
    vec2 uv = vec2(dot(v_world, vec3(1.0, 0.53, 0.34)), dot(v_world, vec3(-0.32, 0.62, 1.0)));
    float clump = vnoise(uv * vec2(2.35, 2.65)) - 0.5;
    float tuft = vnoise((v_world.xy + vec2(1.0, -1.0) * v_world.z) * 6.5) - 0.5;
    float leaf = 0.0;
    if (footprint < 0.085) {
      float layer = v_world.z * 17.0;
      vec2 shift = vec2(31.0, -17.0);
      vec2 coord = v_world.xy * vec2(18.0, 22.0) + floor(layer) * shift;
      leaf = mix(vnoise(coord), vnoise(coord + shift), smoothstep(0.0, 1.0, fract(layer)));
      leaf = (leaf - 0.5) * (1.0 - smoothstep(0.018, 0.085, footprint));
    }
    float dapple = clump * 0.55 + tuft * 0.68 + leaf * 0.80;
    if (v_part > 1.5) {
      // A sprig: a ragged cluster of leaves cut out of its square.
      vec2 q = v_corner;
      float cut = vnoise(q * 3.3 + v_seed * 91.0 + floor(v_world.z * 3.0));
      float holes = vnoise(q * 6.5 - v_seed * 47.0);
      if (length(q) > 0.45 + 0.75 * cut || holes < 0.22) discard;
    } else {
      // Only the rims of the clumps are hollowed out.
      float edge = dot(n, eye);
      if (edge * edge < (0.26 - 0.86 * dapple) * (1.0 - smoothstep(48.0, 92.0, dist))) discard;
    }
    ndl = clamp(0.14 + dot(n, u_sun) * 0.86 + 0.55 * dapple, 0.0, 1.0);
    float shift = (v_seed - 0.5) * 0.30;
    vec3 tint = u_leaf * vec3(1.0 + shift, 1.0 + shift * 0.45, 1.0 - shift * 0.5);
    albedo = linear(tint) * max(0.15, 1.0 + 1.2 * dapple);
  }

  float sun = lit(v_world, 0.004, 0) * 0.62 + 0.38;
  float hemi = 0.5 + 0.5 * n.z;
  vec3 ambient = mix(vec3(0.24, 0.27, 0.26), vec3(0.42, 0.52, 0.68), hemi);
  vec3 light = ambient * open + vec3(1.72, 1.30, 0.76) * ndl * sun * (0.45 + 0.55 * open);
  // Light through the leaves when looking towards the sun.
  if (v_part > 0.5) light += vec3(0.55, 0.50, 0.12) * pow(max(dot(-u_sun, eye), 0.0), 3.0);
  color = vec4(screen(fogged(albedo * light, v_world - u_eye)), 1.0);
}`,co=`${z}${ao}
uniform mat4 u_vp;
void main() {
  mat2 turn;
  gl_Position = u_vp * vec4(place(turn), 1.0);
}`,lo=`${z}
void main() {}`,uo=`${z}${B}${da}${eo}
uniform mat4 u_vp;
uniform vec3 u_eye;
uniform vec2 u_origin;
uniform float u_step;
uniform int u_side;
out vec3 v_col;
void main() {
  vec2 cell = u_origin + (vec2(gl_InstanceID % u_side, gl_InstanceID / u_side) - float(u_side) * 0.5) * u_step;
  vec2 seed = floor(cell / u_step + 0.5);
  float a = hash21(seed);
  float b = hash21(seed + 17.0);
  vec2 en = cell + (vec2(a, b) - 0.5) * u_step * 1.4;
  float z = height(en);
  vec3 ground = photo(en);
  float dist = length(vec3(en, z) - u_eye);
  float reach = float(u_side) * 0.5 * u_step;
  // None on the pad, the dirt track or bare rock, fewer under the crowns.
  float grow = (1.0 - smoothstep(reach * 0.55, reach, dist))
    * step(2.6, length(en))
    * (1.0 - smoothstep(0.55, 0.66, ground.g))
    * step(0.30, hash21(seed + 5.0) + vnoise(en * 0.35) - 0.35);
  int blade = gl_VertexID / 3;
  int point = gl_VertexID % 3;
  float turn = a * 6.28 + float(blade) * 2.2;
  vec2 side = vec2(cos(turn), sin(turn));
  float tall = (0.08 + 0.17 * b * b) * grow;
  vec3 p = vec3(en + side * 0.05 * float(blade - 1), z);
  if (point == 0) p.xy -= side * 0.018 * grow;
  if (point == 1) p.xy += side * 0.018 * grow;
  if (point == 2) p += vec3(vec2(-side.y, side.x) * tall * 0.55 + side * tall * 0.2 * (b - 0.5), tall);
  vec3 albedo = linear(ground) * mix(vec3(0.85, 0.92, 0.70), vec3(1.55, 1.30, 0.75), hash21(seed + 3.0));
  float sun = u_sun.z * lit(vec3(en, z + 0.15), 0.0014, 0);
  float shade = canopy(en);
  vec3 light = vec3(0.47, 0.55, 0.72) * (1.0 - 0.55 * shade) + vec3(0.93, 0.74, 0.47) * sun * (1.0 - 0.4 * shade);
  v_col = fogged(albedo * light * (point == 2 ? 1.25 : 0.72), p - u_eye);
  gl_Position = u_vp * vec4(p, 1.0);
}`,es=`${z}${B}
in vec3 v_col;
out vec4 color;
void main() { color = vec4(screen(v_col), 1.0); }`,ts=`${z}
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_col;
uniform mat4 u_vp;
out vec3 v_col;
out vec3 v_world;
void main() {
  v_col = a_col;
  v_world = a_pos;
  gl_Position = u_vp * vec4(a_pos, 1.0);
}`,ns=`${z}${B}
in vec3 v_col;
in vec3 v_world;
uniform vec3 u_eye;
out vec4 color;
void main() { color = vec4(screen(fogged(linear(v_col) * 1.15, v_world - u_eye)), 1.0); }`,V={sky:[to,no],terrain:[ro,io],tree:[oo,so],shadow:[co,lo],grass:[uo,es],walker:[ts,ns]},H=8,rs=1024;function is([e,t,n,r],i,a){let o=la(i,e,t),s=Math.sin(n),c=Math.cos(n),l=(n,r,i)=>[e+n*c+r*s,t-n*s+r*c,o+i],u=[],d=[],f=(e,t)=>{t.forEach(([n,r,i,o,s],c)=>{let f=u.length/6;for(let d=0;d<H;d++){let f=2*Math.PI*d/H,p=Math.cos(f),m=Math.sin(f),h=c+1===t.length?1.18:.67+.35*Math.max(0,p*a[0]+m*a[1])+.055*c;u.push(...l(n+p*o,r+m*s,i),...e.map(e=>Math.min(1,e*h/255)))}if(c!==0)for(let e=0;e<H;e++){let t=f+e,n=f+(e+1)%H;d.push(t-H,n-H,n,t-H,n,t)}})},p=r,m=.032*Math.sin(2*Math.PI*p),h=.91-.026*Math.cos(4*Math.PI*p),g=[242,128,27],_=[37,62,65];for(let e of[-1,1]){let t=(p+(e>0?.5:0))%1,n=Math.PI*Math.max(0,(t-.57)/.43),r=t<.57?.383-1.344*t:-.383*Math.cos(n),a=e*.105,[s,c]=l(a,r,0),u=la(i,s,c)-o+Math.sin(n)*.13,d=h-u-.08,_=Math.max(Math.hypot(d,r),.01),v=Math.sqrt(Math.max(0,.46**2-.25*_*_))/_,y=[a,.5*r+v*d,h-.5*d+v*r];f([74,47,30],[[a,r+.055,u,.066,.139],[a,r+.055,u+.055,.072,.14],[a,r,u+.14,.061,.071]]),f([40,47,55],[[a,r,u+.106,.063,.075],[a,y[1],y[2],.081,.086],[a+m,0,h,.098,.116]]);let b=e*.22+m,x=-r*.49,S=.053-r*.085,C=[b+.04*e,-r*.85+.08,h-.064+.34*r*r];f([187,125,86],[[C[0],C[1]+.025,C[2]-.09,.046,.05],[C[0],C[1],C[2]+.026,.047,.055]]),f(g,[[C[0],C[1],C[2],.057,.065],[b+.045*e,x,h+.19,.07,.08],[b,S,h+.49,.087,.092],[b,S,h+.56,0,0]])}f(g,[[m,0,h-.04,.204,.148],[m,.012,h+.12,.18,.14],[m,.054,h+.455,.234,.163],[m,.07,h+.557,.185,.133],[m,.07,h+.588,0,0]]),f([69,44,31],[[m,.078,h+.545,.078,.065],[m,.092,h+.65,.106,.109],[m,.095,h+.764,.099,.098]]),f([255,177,49],[[m,.083,h+.707,.118,.117],[m,.083,h+.761,.113,.115],[m,.09,h+.82,.074,.072],[m,.09,h+.844,0,0]]),f([201,88,23],[[m,.08,h+.706,.121,.123],[m,.08,h+.738,.122,.122]]),f([226,102,17],[[m,0,h+.51,.14,.142],[m,0,h+.592,.147,.133],[m,.032,h+.611,.105,.09]]);for(let e of[-1,1])f(_,[[m+e*.126,-.083,h+.373,.028,.039],[m+e*.163,-.054,h+.502,.027,.041],[m+e*.15,.02,h+.565,.023,.04]]);return f(_,[[m,-.149,h+.035,.134,.096],[m,-.141,h+.189,.163,.113],[m,-.099,h+.482,.152,.119],[m,-.09,h+.545,.108,.092],[m,-.09,h+.562,0,0]]),f([64,97,96],[[m,-.244,h+.086,.119,.024],[m,-.232,h+.281,.124,.047],[m,-.225,h+.314,0,0]]),f([216,197,135],[[m,-.208,h+.365,.097,.027],[m,-.204,h+.39,.097,.027]]),{vertices:new Float32Array(u),indices:new Uint16Array(d)}}var U=[960,540],as=8,os=2048,ss=260,cs=[[84,98,46],[52,80,54],[96,104,58]],ls=90,us=.62;function W(e,[t,n]){let r=tt(e,t,n);if(!e.getProgramParameter(r,e.LINK_STATUS))throw Error(e.getProgramInfoLog(r)??`link`);let i=new Map;return{use:()=>e.useProgram(r),at:t=>(i.has(t)||i.set(t,e.getUniformLocation(r,t)),i.get(t)??null)}}function ds(e,t,n){let r=e.createTexture();e.activeTexture(e.TEXTURE0+t),e.bindTexture(e.TEXTURE_2D,r);let i=[[e.TEXTURE_MIN_FILTER,n],[e.TEXTURE_MAG_FILTER,n===e.NEAREST?e.NEAREST:e.LINEAR],[e.TEXTURE_WRAP_S,e.CLAMP_TO_EDGE],[e.TEXTURE_WRAP_T,e.CLAMP_TO_EDGE]];for(let[t,n]of i)e.texParameteri(e.TEXTURE_2D,t,n);return r}function G(e,t,n,r=e.STATIC_DRAW){let i=e.createBuffer();return e.bindBuffer(t,i),e.bufferData(t,n,r),i}function K(e,t,n,r,i,a=0){e.enableVertexAttribArray(t),e.vertexAttribPointer(t,n,e.FLOAT,!1,r,i),e.vertexAttribDivisor(t,a)}function ec(e,t){let n=1024,r=document.createElement(`canvas`);r.width=r.height=n;let i=r.getContext(`2d`);if(!i)throw Error(`2d`);let a=n/(2*ss);i.fillStyle=`#000`,i.fillRect(0,0,n,n);for(let{stand:r}of e)for(let e=0;e<r.length;e+=8){let[o=0,s=0,,c=0,l=0]=r.subarray(e,e+5),u=n/2+(o-t[0]*c*.25)*a,d=n/2+(s-t[1]*c*.25)*a,f=Math.max(l*1.35*a,1),p=i.createRadialGradient(u,d,0,u,d,f);p.addColorStop(0,`rgba(255,255,255,0.85)`),p.addColorStop(.55,`rgba(255,255,255,0.55)`),p.addColorStop(1,`rgba(255,255,255,0)`),i.fillStyle=p,i.fillRect(u-f,d-f,f*2,f*2)}return r}function tc(e,t){let n=W(e,V.sky),r=W(e,V.terrain),i=W(e,V.tree),a=W(e,V.shadow),o=W(e,V.grass),s=W(e,V.walker),c=e.createVertexArray(),{grid:l,sun:u}=t,d=aa(u,ss);ds(e,0,e.NEAREST),e.pixelStorei(e.UNPACK_ALIGNMENT,1),e.texImage2D(e.TEXTURE_2D,0,e.R32F,l.nx,l.ny,0,e.RED,e.FLOAT,l.heights);let f=e.getExtension(`EXT_texture_filter_anisotropic`);t.photos.forEach((t,n)=>{ds(e,1+n,e.LINEAR_MIPMAP_LINEAR),e.texImage2D(e.TEXTURE_2D,0,e.RGB8,e.RGB,e.UNSIGNED_BYTE,t.image),e.generateMipmap(e.TEXTURE_2D),f&&e.texParameterf(e.TEXTURE_2D,f.TEXTURE_MAX_ANISOTROPY_EXT,8)});let p=ds(e,4,e.NEAREST);e.texStorage2D(e.TEXTURE_2D,1,e.DEPTH_COMPONENT24,os,os),ds(e,5,e.LINEAR),e.texImage2D(e.TEXTURE_2D,0,e.R8,e.RED,e.UNSIGNED_BYTE,ec(t.trees,u));let m=t.rings.map(t=>{let n=e.createVertexArray();return e.bindVertexArray(n),G(e,e.ARRAY_BUFFER,t.verts),K(e,0,2,8,0),G(e,e.ELEMENT_ARRAY_BUFFER,t.indices),{vao:n,count:t.indices.length,step:t.step}}),h=t.trees.map(({crown:t,meshes:n,stand:r})=>({crown:t,stand:r,lists:n.map(()=>new Float32Array(r.length)),meshes:n.map(({verts:t,indices:n})=>{let i=e.createVertexArray();e.bindVertexArray(i),G(e,e.ARRAY_BUFFER,t),K(e,0,3,32,0),K(e,1,3,32,12),K(e,2,2,32,24),G(e,e.ELEMENT_ARRAY_BUFFER,n);let a=G(e,e.ARRAY_BUFFER,r.byteLength,e.DYNAMIC_DRAW);return K(e,3,4,32,0,1),K(e,4,4,32,16,1),{vao:i,count:n.length,places:a}})})),g={vao:e.createVertexArray(),count:0,verts:null,index:null};e.bindVertexArray(g.vao),g.verts=G(e,e.ARRAY_BUFFER,rs*24,e.DYNAMIC_DRAW),K(e,0,3,24,0),K(e,1,3,24,12),g.index=G(e,e.ELEMENT_ARRAY_BUFFER,rs*12,e.DYNAMIC_DRAW),e.bindVertexArray(null);let _=e.createFramebuffer();e.bindFramebuffer(e.FRAMEBUFFER,_),e.framebufferTexture2D(e.FRAMEBUFFER,e.DEPTH_ATTACHMENT,e.TEXTURE_2D,p,0),e.drawBuffers([e.NONE]),e.viewport(0,0,os,os),e.enable(e.DEPTH_TEST),e.clear(e.DEPTH_BUFFER_BIT),a.use(),e.uniformMatrix4fv(a.at(`u_vp`),!1,d);for(let t of h){let n=t.meshes[0];n&&(e.uniform2fv(a.at(`u_crown`),t.crown),e.bindVertexArray(n.vao),e.bindBuffer(e.ARRAY_BUFFER,n.places),e.bufferSubData(e.ARRAY_BUFFER,0,t.stand),e.drawElementsInstanced(e.TRIANGLES,n.count,e.UNSIGNED_INT,0,t.stand.length/8))}e.deleteFramebuffer(_);let v=Math.min(4,e.getParameter(e.MAX_SAMPLES)),[y,b,x]=[e.createFramebuffer(),e.createFramebuffer(),e.createFramebuffer()],S=e.createRenderbuffer(),C=e.createRenderbuffer(),ee=e.createRenderbuffer(),te=e.createRenderbuffer();function w(t,n){e.bindFramebuffer(e.FRAMEBUFFER,t);for(let[t,r,i,a,o,s]of n)e.bindRenderbuffer(e.RENDERBUFFER,r),e.renderbufferStorageMultisample(e.RENDERBUFFER,s,i,a,o),e.framebufferRenderbuffer(e.FRAMEBUFFER,t,e.RENDERBUFFER,r);if(e.checkFramebufferStatus(e.FRAMEBUFFER)!==e.FRAMEBUFFER_COMPLETE)throw Error(`framebuffer`)}w(x,[[e.COLOR_ATTACHMENT0,te,e.RGBA8,U[0],U[1],0]]);let ne=[0,0];function T(t,n){(ne[0]!==t||ne[1]!==n)&&(ne=[t,n],w(y,[[e.COLOR_ATTACHMENT0,S,e.RGBA8,t,n,v],[e.DEPTH_ATTACHMENT,C,e.DEPTH_COMPONENT24,t,n,v]]),w(b,[[e.COLOR_ATTACHMENT0,ee,e.RGBA8,t,n,0]]))}let E=[[0,0,F[0],F[1]],[F[0],F[1],ui[0],ui[1]]],D=new Uint8Array(as+U[0]*U[1]*4);D[0]=2;let re=G(e,e.PIXEL_PACK_BUFFER,U[0]*U[1]*4,e.STREAM_READ);e.bindBuffer(e.PIXEL_PACK_BUFFER,null);let O=null,ie=e.getExtension(`WEBGL_debug_renderer_info`);return{draw:function(a,f,p,_){T(f,p);let v=f/p,x=ia(a,v);e.bindFramebuffer(e.FRAMEBUFFER,y),e.viewport(0,0,f,p),e.depthMask(!0),e.clear(e.DEPTH_BUFFER_BIT),e.disable(e.DEPTH_TEST),e.disable(e.CULL_FACE),n.use(),e.uniform3fv(n.at(`u_sun`),u),e.uniform3fv(n.at(`u_eye`),a.at),e.uniform3fv(n.at(`u_f`),a.f),e.uniform3f(n.at(`u_r`),a.r[0]*a.tan,a.r[1]*a.tan,a.r[2]*a.tan);let S=a.tan/v;e.uniform3f(n.at(`u_u`),a.u[0]*S,a.u[1]*S,a.u[2]*S),e.bindVertexArray(c),e.drawArrays(e.TRIANGLES,0,3),e.enable(e.DEPTH_TEST);let C=n=>{n.use(),e.uniformMatrix4fv(n.at(`u_vp`),!1,x),e.uniformMatrix4fv(n.at(`u_light`),!1,d),e.uniform3fv(n.at(`u_sun`),u),e.uniform3fv(n.at(`u_eye`),a.at),e.uniform4f(n.at(`u_grid`),l.west,l.south,l.cell,0),e.uniform1i(n.at(`u_heights`),0),e.uniform1i(n.at(`u_shadow`),4),e.uniform1i(n.at(`u_canopy`),5),e.uniform3fv(n.at(`u_mean`),t.mean),t.photos.forEach((t,r)=>{e.uniform1i(n.at(`u_ortho${r}`),1+r),e.uniform4fv(n.at(`u_xform[${r}]`),t.xform),e.uniform2fv(n.at(`u_edge[${r}]`),t.edge)})};if(C(r),e.uniform3fv(r.at(`u_drone`),a.drone),e.uniform3f(r.at(`u_walker`),_?.[0]??0,_?.[1]??0,+!!_),e.enable(e.CULL_FACE),m.forEach((t,n)=>{n&&e.enable(e.POLYGON_OFFSET_FILL),e.polygonOffset(n,1.5*n),e.uniform2f(r.at(`u_origin`),Math.round(a.at[0]/t.step)*t.step,Math.round(a.at[1]/t.step)*t.step),e.bindVertexArray(t.vao),e.drawElements(e.TRIANGLES,t.count,e.UNSIGNED_INT,0)}),e.disable(e.POLYGON_OFFSET_FILL),e.disable(e.CULL_FACE),i.use(),e.uniformMatrix4fv(i.at(`u_vp`),!1,x),e.uniformMatrix4fv(i.at(`u_light`),!1,d),e.uniform3fv(i.at(`u_sun`),u),e.uniform3fv(i.at(`u_eye`),a.at),e.uniform1i(i.at(`u_shadow`),4),h.forEach((t,n)=>{let[r,o]=t.lists,s=cs[n];if(!r||!o||!s)return;let c=ca(t.stand,a.at,r,o);e.uniform2fv(i.at(`u_crown`),t.crown),e.uniform3f(i.at(`u_leaf`),s[0]/255,s[1]/255,s[2]/255),t.meshes.forEach((n,r)=>{let a=c[r],o=t.lists[r],s=E[r];a&&o&&s&&(e.uniform4fv(i.at(`u_fade`),s),e.bindVertexArray(n.vao),e.bindBuffer(e.ARRAY_BUFFER,n.places),e.bufferSubData(e.ARRAY_BUFFER,0,o,0,a*8),e.drawElementsInstanced(e.TRIANGLES,n.count,e.UNSIGNED_INT,0,a))})}),_){let t=is(_,l,u);s.use(),e.uniformMatrix4fv(s.at(`u_vp`),!1,x),e.uniform3fv(s.at(`u_sun`),u),e.uniform3fv(s.at(`u_eye`),a.at),e.bindVertexArray(g.vao),e.bindBuffer(e.ARRAY_BUFFER,g.verts),e.bufferSubData(e.ARRAY_BUFFER,0,t.vertices),e.bufferSubData(e.ELEMENT_ARRAY_BUFFER,0,t.indices),e.drawElements(e.TRIANGLES,t.indices.length,e.UNSIGNED_SHORT,0)}if(a.drone[2]<45){C(o);let t=ls*us/4,n=e=>Math.round((a.at[e]+a.f[e]*t)/us)*us;e.uniform2f(o.at(`u_origin`),n(0),n(1)),e.uniform1f(o.at(`u_step`),us),e.uniform1i(o.at(`u_side`),ls),e.bindVertexArray(c),e.drawArraysInstanced(e.TRIANGLES,0,9,8100)}e.bindVertexArray(null),e.bindFramebuffer(e.READ_FRAMEBUFFER,y),e.bindFramebuffer(e.DRAW_FRAMEBUFFER,b),e.blitFramebuffer(0,0,f,p,0,0,f,p,e.COLOR_BUFFER_BIT,e.NEAREST),e.bindFramebuffer(e.READ_FRAMEBUFFER,b),e.bindFramebuffer(e.DRAW_FRAMEBUFFER,null),e.blitFramebuffer(0,0,f,p,0,0,f,p,e.COLOR_BUFFER_BIT,e.NEAREST)},capture:function(t){if(O)return;let[n,r]=U;e.bindFramebuffer(e.READ_FRAMEBUFFER,b),e.bindFramebuffer(e.DRAW_FRAMEBUFFER,x);let[i=0,a=0]=ne;e.blitFramebuffer(0,0,i,a,0,r,n,0,e.COLOR_BUFFER_BIT,e.LINEAR),e.bindFramebuffer(e.READ_FRAMEBUFFER,x),e.bindBuffer(e.PIXEL_PACK_BUFFER,re),e.readPixels(0,0,n,r,e.RGBA,e.UNSIGNED_BYTE,0),e.bindBuffer(e.PIXEL_PACK_BUFFER,null);let o=e.fenceSync(e.SYNC_GPU_COMMANDS_COMPLETE,0);o&&(O={sync:o,at:t}),e.flush()},collect:function(t){if(!O)return null;let n=e.clientWaitSync(O.sync,0,0);if(n===e.TIMEOUT_EXPIRED)return null;let{sync:r,at:i}=O;return O=null,e.deleteSync(r),n===e.WAIT_FAILED?null:(e.bindBuffer(e.PIXEL_PACK_BUFFER,re),e.getBufferSubData(e.PIXEL_PACK_BUFFER,0,D,as),e.bindBuffer(e.PIXEL_PACK_BUFFER,null),new DataView(D.buffer).setUint32(4,Math.max(0,Math.round(t-i)),!0),D)},card:String(e.getParameter(ie?ie.UNMASKED_RENDERER_WEBGL:e.RENDERER))}}function nc(e){let t=new DataView(e).getUint32(0,!0),n=JSON.parse(new TextDecoder().decode(new Uint8Array(e,4,t))),r=4+t,i=({at:t,len:n})=>new Float32Array(e,r+t,n),a=({at:t,len:n})=>new Uint32Array(e,r+t,n);return{grid:{...n.grid,heights:i(n.grid.heights)},rings:n.rings.map(e=>({step:e.step,verts:i(e.verts),indices:a(e.indices)})),trees:n.trees.map(e=>({crown:e.crown,stand:i(e.stand),meshes:e.meshes.map(e=>({verts:i(e.verts),indices:a(e.indices)}))})),ortho:n.ortho,mean:n.mean,sun:n.sun}}async function rc(e){let t=async t=>{let n=await fetch(new URL(`scene/${e}/${t}`,document.baseURI));if(!n.ok)throw Error(`${t}: ${n.status}`);return n},{ortho:n,...r}=nc(await(await t(`scene.bin`)).arrayBuffer()),i=await Promise.all(n.map(async({xform:e,fade:n},r)=>({image:await createImageBitmap(await(await t(`ortho${r}.jpg`)).blob()),xform:e,edge:n})));return{...r,photos:i}}var ic=250,ac=1e4,q=document.createElement(`canvas`);q.className=`invisible block h-full w-full`,q.setAttribute(`aria-hidden`,`true`);var J=null,oc=null,Y=``,sc=!1,X=[],cc=0,Z=null,Q=null,lc=``,uc=0,$=0,dc=0,el=[],tl=0,nl=function(){let e=1,t=0,n=0,r=[];return i=>{if(r.push(i),r.length<90)return e;let a=r.sort((e,t)=>e-t)[60];return r=[],n>0&&n--,a>20&&e>.5?(e=Math.max(.5,e*.85),n=20,t=0):a<17.5&&e<1&&!n&&++t>=4&&(e=Math.min(1,e*1.1),t=0),e}}(),rl=1,il=new TextEncoder;function al(e){let t=il.encode(JSON.stringify(e)),n=new Uint8Array(t.length+1);n[0]=1,n.set(t,1),ee(n)}function ol(e,t=!0){Y=String(e instanceof Error?e.message:e).slice(0,200),J=null,q.classList.add(`invisible`),al({state:`off`,why:Y}),console.warn(`world`,Y),t&&setTimeout(()=>{Y=``},ac)}async function sl(e){sc=!0,al({state:`loading`});try{if(!(oc??=q.getContext(`webgl2`,{alpha:!1,antialias:!1,depth:!1,powerPreference:`high-performance`})))throw Error(`WebGL 2`);let t=await rc(e.version);if(oc.isContextLost())throw Error(`context lost`);J=tc(oc,t),lc=``}catch(e){ol(e)}sc=!1}q.addEventListener(`webglcontextlost`,e=>{e.preventDefault(),ol(`context lost`,!1)}),q.addEventListener(`webglcontextrestored`,()=>{Y=``}),document.addEventListener(`visibilitychange`,()=>{document.hidden&&X.length&&al({state:`off`,why:`hidden`})});function cl(e){cc=requestAnimationFrame(cl);let t=C(`scene`).peek();if(!t){Z=Q=null,q.classList.add(`invisible`);return}if(!J){!sc&&!Y&&sl(t),e-$>=ic&&($=e,al(Y?{state:`off`,why:Y}:{state:`loading`}));return}let n=C(`pose`).peek();if(!n)return;Q?.pose!==n&&(Z=Q,Q={pose:n,at:e});let r=dc?e-dc:0;dc=e;let i=X.at(-1);if(!i?.clientWidth)return;let a=Z?Q.at-Z.at:0,o=a>0&&a<200?(e-Q.at)/a:1,s=Z?sa(Z.pose,Q.pose,o):Q.pose,[c,l]=ua(i.clientWidth,i.clientHeight,devicePixelRatio,t.quality*rl);(q.width!==c||q.height!==l)&&(q.width=c,q.height=l,lc=``),q.style.imageRendering=t.fast?`pixelated`:`auto`;let u=t.readback&&e-uc>=33,d=JSON.stringify(s);if(d!==lc||u){try{J.draw(s,c,l,s.walker),u&&(uc=e,J.capture(e))}catch(e){ol(e);return}d!==lc&&r>0&&r<250&&(rl=nl(r),el.push(Math.round(r*100)/100)),lc=d,q.classList.remove(`invisible`)}if(t.readback){let e=J.collect(performance.now());e&&ee(e)}if(tl++,e-$>=ic){let t=$?tl*1e3/(e-$):0;$=e,tl=0,q.dataset.fps=t.toFixed(0),q.dataset.size=`${c}x${l}`,al({state:`on`,w:c,h:l,fps:t,gpu:J.card,ms:el}),el=[]}}function ll(e){return X.push(e),e.append(q),lc=``,dc=0,cc||=requestAnimationFrame(cl),()=>{X.splice(X.lastIndexOf(e),1);let t=X.at(-1);t?t.append(q):(cancelAnimationFrame(cc),cc=0,q.remove())}}function ul({onShow:n}){let r=b(`scene`);b(`pose`);let i=t(null),a=!!r;return e(()=>{if(a&&i.current)return n(),ll(i.current)},[a]),h(`div`,{ref:i,class:`pointer-events-none absolute inset-0`})}function dl({channel:n,fill:r,children:i,class:a}){let o=t(null),[s,c]=l(16/9);return e(()=>{if(o.current)return it(o.current,n,(e,t)=>c(e/t))},[n]),h(`div`,{class:d(`@container-size absolute inset-0 overflow-hidden`,a),children:h(`div`,{class:`absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2`,style:{aspectRatio:s,width:`${r?`max`:`min`}(100cqw, calc(100cqh * ${s}))`},children:[h(`canvas`,{ref:o,class:`block h-full w-full`}),n===0&&h(ul,{onShow:()=>c(16/9)}),i]})})}function eu({boxes:e}){return h(c,{children:e.map(e=>h(`div`,{class:d(`absolute border-2 border-current shadow-[0_0_0_1px_rgb(0_0_0/.5)]`,m[e.tone]),style:{left:`${e.x*100}%`,top:`${e.y*100}%`,width:`${e.w*100}%`,height:`${e.h*100}%`},children:h(`span`,{class:d(`absolute left-[-2px] whitespace-nowrap px-1.5 font-semibold text-ink text-xs`,f[e.tone],e.y>.05?`bottom-full`:`top-0`),children:e.label})},`${e.label}${e.x}${e.y}`))})}function tu({x:e,y:t,label:n,tone:r,ring:i}){return h(`div`,{class:d(`absolute inset-0`,m[r]),children:[i&&h(`svg`,{class:`absolute inset-0 h-full w-full`,viewBox:`0 0 1 1`,preserveAspectRatio:`none`,"aria-hidden":`true`,children:h(`polygon`,{points:i.map(e=>e.join()).join(` `),fill:`none`,stroke:`currentColor`,"stroke-width":`2`,"stroke-dasharray":`6 5`,"vector-effect":`non-scaling-stroke`})}),e>=0&&e<=1&&t>=0&&t<=1&&h(`span`,{class:`absolute grid -translate-x-1/2 -translate-y-full justify-items-center gap-1 pb-1`,style:{left:`${e*100}%`,top:`${t*100}%`},children:[h(`span`,{class:`on-video whitespace-nowrap font-medium text-sm`,children:n}),h(`span`,{class:`size-2 rotate-45 bg-current`})]})]})}function nu({children:e}){let t=C(`picture`).value,n=C(`boxes`).value,r=C(`aim`).value;return h(dl,{channel:0,fill:t.fill,class:d(!t.live&&`[&_canvas]:opacity-35`),children:[e,r&&h(tu,{...r}),h(eu,{boxes:n})]})}var ru=1280,iu=44,au=40,ou=1275;function su(e,t){let n=e=>au-Math.min(1,Math.max(0,e/Math.max(t,1)))*36,r=e.length;return{line:r?e.map((e,t)=>`${t?`L`:`M`}${(t/Math.max(1,r-1)*ou).toFixed(1)} ${n(e).toFixed(1)}`).join(``):`M0 ${au}H${ou}`,at:t=>r?n(e[Math.round(t*(r-1))]??0):au}}function cu({trace:e,solid:t,class:n}){let{line:r,at:i}=su(e.heights,e.top),a=(t,n)=>{let r=Math.max(2,Math.ceil((n-t)*(e.heights.length-1))+1);return Array.from({length:r},(e,a)=>{let o=t+(n-t)*a/(r-1);return`${a?`L`:`M`}${(o*ou).toFixed(1)} ${(i(o)+5).toFixed(1)}`}).join(``)};return h(`svg`,{class:n,viewBox:`0 0 ${ru} ${iu}`,preserveAspectRatio:`none`,"aria-hidden":`true`,children:[t&&h(`path`,{d:`${r}L${ru} ${i(1)}V${iu}H0Z`,fill:t}),e.takes.map(([e,t])=>h(`path`,{d:a(e,t),fill:`none`,stroke:`var(--color-red-solid)`,"stroke-width":`3`,"vector-effect":`non-scaling-stroke`},e)),h(`path`,{d:r,fill:`none`,stroke:`var(--color-flare)`,"stroke-width":`2.5`,"stroke-linejoin":`round`,"vector-effect":`non-scaling-stroke`}),e.photos.map(e=>h(`path`,{d:`M${e*ou} ${i(e)-5}v10`,stroke:`var(--color-paper)`,"stroke-width":`2`,"vector-effect":`non-scaling-stroke`},e))]})}function lu({side:e}){let t=C(`motion`),n=v(()=>{let[n=0,r=0]=t.value.sticks.slice(e,e+2);return`translate(${n*11} ${-r*11})`});return h(`svg`,{class:`size-9.5 compact:size-8`,viewBox:`0 0 34 34`,"aria-hidden":`true`,children:[h(`path`,{d:`M8 1h25v25l-7 7H1V8z`,fill:`none`,stroke:`var(--color-line-2)`}),h(`path`,{d:`M17 6v22M6 17h22`,stroke:`var(--color-line)`}),h(`rect`,{x:`14`,y:`14`,width:`6`,height:`6`,fill:`var(--color-paper)`,transform:n})]})}var uu={height:{label:g(`Altura`),unit:`m`,digits:1},speed:{label:g(`Velocidad`),unit:`km/h`,digits:1},climb:{label:g(`Vertical`),unit:`m/s`,digits:1,plus:!0},distance:{label:g(`Distancia`),unit:`m`,digits:0},throttle:{label:g(`Gas`),unit:`%`,digits:0}};function du({kind:e}){let t=C(`motion`),{label:n,unit:r,digits:a,plus:o}=uu[e],c=v(()=>e===`distance`&&(t.value.distance??0)>=1e3),l=v(()=>{let n=t.value[e];return c.value?s((n??0)/1e3,2):s(n,a,o)}),u=e===`height`?C(`flight`).value.heightLabel:i(n);return h(`div`,{class:`flex min-w-0 items-center gap-2.5 compact:gap-2`,children:[h(k,{value:l.value,class:`text-d3 compact:text-d2`}),h(`span`,{class:`grid text-paper-2 text-sm leading-tight compact:text-xs`,children:[h(`span`,{class:`truncate`,children:u}),h(`span`,{children:c.value?`km`:r})]})]})}function ed(){let e=C(`flight`).value.battery,t=e?.percent??null,n=e&&!e.stale&&(e.tone===`warn`||e.tone===`danger`),r=!e||e.stale?`text-paper-3`:n?m[e.tone]:`text-paper`,a=t==null&&e?.volts!=null;return h(`div`,{class:`flex items-center gap-2.5 compact:gap-2`,children:[t!=null&&h(`span`,{class:`cut h-4 w-27 bg-plate-3 [--cut:4px] compact:w-16`,role:`img`,"aria-label":`${i(`Batería`)} ${t} %`,children:h(`span`,{class:d(`absolute inset-y-0 left-0 bg-current`,r),style:{width:`${Math.max(t,0)}%`}})}),h(k,{value:a?s(e.volts,2):s(t),class:d(`text-d3 compact:text-d2`,r)}),h(`span`,{class:`grid text-paper-2 text-sm leading-tight compact:text-xs`,children:[h(`span`,{children:i(`Batería`)}),h(`span`,{children:a?`V`:`%`})]})]})}function td(){let e=C(`trace`).value,{readings:t}=C(`flight`).value;return h(`footer`,{class:`relative z-10 h-20 bg-night compact:h-15`,children:[h(cu,{trace:e,solid:`#000`,class:`pointer-events-none absolute inset-x-0 -top-8.5 h-11 w-full compact:-top-6.5 compact:h-8`}),h(`div`,{class:`absolute inset-x-4 top-2 bottom-0 flex items-center gap-5 compact:inset-x-3 compact:top-1 compact:gap-3`,children:[h(`div`,{class:`flex w-26 shrink-0 gap-2.5 compact:w-21 compact:gap-2`,role:`img`,"aria-label":i(`Mandos`),children:[h(lu,{side:0}),h(lu,{side:2})]}),h(`div`,{class:`grid min-w-0 flex-1 items-center gap-5 compact:gap-3`,style:{gridTemplateColumns:`repeat(${t.length}, minmax(0, 1fr))`},children:t.map(e=>h(du,{kind:e},e))}),h(ed,{})]})]})}var nd=`cut cut-8 edge flex h-11 items-center bg-plate font-medium transition-colors`;function rd({label:e,children:t,tone:n}){return h(`span`,{class:`flex items-baseline gap-1.5 whitespace-nowrap`,children:[h(`span`,{class:`font-normal text-paper-2 text-sm`,children:e}),h(`span`,{class:d(`font-semibold tabular-nums`,n),children:t})]})}function id({onClose:e}){let t=b(`diagnosis`);return h(ie,{onClose:e,label:i(`Estado del enlace`),class:`top-13 right-0 w-84 px-5 py-3`,children:[h(`dl`,{children:t?.rows.map(e=>h(`div`,{class:`flex items-baseline justify-between gap-4 border-line border-b py-2 last:border-0`,children:[h(`dt`,{class:`text-paper-2 text-sm`,children:e.label}),h(`dd`,{class:d(`text-right font-medium text-sm tabular-nums`,m[e.tone]),children:e.value})]},e.label))}),t?.notes.map(e=>h(`p`,{class:`pt-3 text-paper-2 text-sm`,children:e},e)),h(`button`,{type:`button`,onClick:()=>T(`page`,{to:`settings`,at:`log`}),class:`mt-1 h-11 w-full text-left font-medium text-paper-2 text-sm hover:text-paper`,children:i(`Abrir el registro`)})]})}function ad(){let e=C(`flight`).value,[t,n]=l(!1);if(e.source===`none`)return h(`span`,{});let{gps:r,link:o}=e;return h(`div`,{class:`relative flex justify-end gap-2`,children:[h(`button`,{type:`button`,"aria-label":i(`Solo la imagen (F8)`),title:i(`Solo la imagen (F8)`),onClick:()=>T(`viewer`),class:d(nd,`w-11 shrink-0 justify-center hover:bg-plate-2`),children:h(a,{name:`maximize`,size:18})}),h(`button`,{type:`button`,"aria-expanded":t,title:i(`Estado del enlace`),onClick:()=>n(!t),class:d(nd,`gap-4 px-3.5 hover:bg-plate-2 compact:gap-3 compact:px-3`),children:[r&&h(rd,{label:i(`GPS`),tone:r.tone===`ok`?void 0:m[r.tone],children:r.satellites==null?`—`:String(r.satellites)}),h(rd,{label:i(`Enlace`),tone:o.tone===`ok`?void 0:m[o.tone],children:o.age||`—`}),e.airborne!=null&&h(rd,{label:i(`En vuelo`),children:p(e.airborne)})]}),t&&h(id,{onClose:()=>n(!1)})]})}function od(){let{name:e,link:t,source:n}=C(`flight`).value,{mode:r}=C(`deck`).value,o=C(`view`).value.unseen,s=n===`sim`||n===`clip`?`info`:t.tone;return h(`header`,{class:`absolute inset-x-3 top-3 z-20 grid grid-cols-[1fr_auto_1fr] items-start gap-3`,children:[h(`div`,{class:`flex min-w-0 gap-2`,children:[h(`button`,{type:`button`,"aria-label":o?i(`Menú: ~ avisos sin ver`,o):i(`Menú`),title:i(`Menú`),onClick:()=>T(`menu`),class:d(nd,`w-12 shrink-0 justify-center hover:bg-plate-2`),children:[h(a,{name:`menu`,size:22}),!!o&&h(`span`,{class:`absolute top-2 right-2 size-1.75 rotate-45 bg-amber`})]}),h(`div`,{class:d(nd,`min-w-0 gap-2.5 pr-1.5 pl-3.5`,!r&&`pr-3.5`),children:[h(`span`,{class:d(`size-1.75 shrink-0 rotate-45`,f[s]),"aria-hidden":`true`}),h(`span`,{class:`truncate`,children:t.text||e}),r&&h(`button`,{type:`button`,"aria-pressed":r.sport,"aria-disabled":!r.can,title:r.why??void 0,onClick:()=>T(`mode`,{sport:!r.sport}),class:d(`h-8 whitespace-nowrap px-2.5 text-sm hover:bg-plate-3`,r.sport?`font-semibold text-amber`:`font-normal text-paper-2`),children:r.label})]})]}),h(lt,{}),h(ad,{})]})}function sd({label:e}){return h(`button`,{type:`button`,title:i(`Intercambiar (V)`),onClick:()=>T(`swap`),class:`cut edge h-50 w-88 bg-night compact:h-34 compact:w-60`,children:[h(dl,{channel:1,fill:!0}),h(`span`,{class:`absolute top-0 right-0 bg-night px-2 text-xs`,children:e})]})}function cd({title:e,detail:t}){return h(`div`,{class:`absolute inset-x-48 bottom-24 grid justify-items-center gap-2 text-center compact:inset-x-40 compact:bottom-16`,children:[h(`h2`,{class:`display on-video text-d2`,children:e}),t&&h(`p`,{class:`on-video max-w-120 text-paper-2`,children:t})]})}function ld(){let[n,r]=l(!0),i=t(0);return e(()=>{let e=()=>{r(!0),clearTimeout(i.current),i.current=window.setTimeout(()=>r(!1),2500)};e();for(let t of[`pointermove`,`pointerdown`])addEventListener(t,e);return()=>{clearTimeout(i.current);for(let t of[`pointermove`,`pointerdown`])removeEventListener(t,e)}},[]),n}function ud({parts:e}){let t=C(`motion`).value,n=C(`flight`).value,{record:r}=C(`deck`).value,a=ld(),o=t=>e.includes(t),{battery:l,link:u}=n,f=l&&(l.tone===`warn`||l.tone===`danger`||(l.percent??100)<=30),g=`on-video absolute grid gap-1`;return h(c,{children:[o(`heading`)&&h(`div`,{class:`absolute top-3 left-1/2 -translate-x-1/2`,children:h(lt,{})}),h(`div`,{class:d(g,`bottom-6 left-8 grid-flow-col items-end gap-10`),children:[o(`height`)&&h(dd,{value:s(t.height,1),unit:`m`,label:n.heightLabel}),o(`speed`)&&h(dd,{value:s(t.speed,1),unit:`km/h`,label:i(`Velocidad`)}),o(`summary`)&&h(dd,{value:s(t.distance),unit:`m`,label:i(`Distancia`)})]}),h(`div`,{class:d(g,`top-5 right-8 grid-flow-col items-center gap-6 text-right`),children:[r?.on&&h(`span`,{class:`flex items-center gap-2 font-medium tabular-nums`,children:[h(`span`,{class:`size-2.5 rounded-full bg-red-solid`}),h(`span`,{class:`sr-only`,children:i(`Grabando`)}),p(r.since)]}),o(`link`)&&u.age&&h(`span`,{class:`font-medium tabular-nums`,children:[i(`Enlace`),` `,u.age]}),o(`summary`)&&n.airborne!=null&&h(`span`,{class:`font-medium tabular-nums`,children:p(n.airborne)}),l&&(o(`battery`)||f)&&h(k,{value:l.percent==null?`${s(l.volts,2)} V`:`${s(l.percent)} %`,class:d(`text-d2`,f&&m[l.tone===`ok`?`warn`:l.tone])})]}),o(`map`)&&h(`div`,{class:`absolute right-8 bottom-6`,children:h(sn,{})}),h(`div`,{class:`absolute top-5 left-8 grid justify-items-start gap-3`,children:[h(`span`,{class:d(`on-video font-medium`,u.tone!==`ok`&&m[u.tone]),children:u.text||n.name}),h(E,{icon:`minimize`,class:d(`focus-visible:opacity-100`,!a&&`pointer-events-none opacity-0`),onClick:()=>T(`viewer`),children:i(`Salir del visor`)})]})]})}function dd({value:e,unit:t,label:n}){return h(`span`,{class:`grid`,children:[h(`span`,{class:`font-medium text-sm`,children:n}),h(`span`,{class:`flex items-baseline gap-1.5`,children:[h(k,{value:e,class:`text-d3`}),h(`span`,{class:`font-medium`,children:t})]})]})}function ef(){let e=C(`view`).value,t=C(`picture`).value,n=`top-19 left-1/2 w-max max-w-[min(720px,calc(100vw-250px))] -translate-x-1/2`;return e.viewer?h(`main`,{class:`relative h-full overflow-hidden bg-night`,children:[h(nu,{children:e.parts.includes(`horizon`)&&h(nn,{})}),!t.live&&h(cd,{title:t.title,detail:t.detail}),h(ud,{parts:e.parts}),h(le,{class:n})]}):h(`main`,{class:`flex h-full flex-col bg-night`,children:[h(`div`,{class:`relative min-h-0 flex-1 overflow-hidden`,children:[h(nu,{children:e.hud&&h(nn,{})}),!t.live&&h(cd,{title:t.title,detail:t.detail}),t.credit&&h(`span`,{class:`on-video absolute right-3.5 bottom-10 text-xs compact:bottom-8`,children:t.credit}),h(od,{}),h(ri,{}),h(li,{}),h(`div`,{class:`absolute bottom-12 left-3 z-10 flex items-end gap-3 compact:bottom-9`,children:[e.hud&&h(sn,{}),t.inset&&h(sd,{label:t.inset.label})]}),h(er,{}),h(le,{class:n}),h(dn,{})]}),h(td,{})]})}var tf=[{to:`connect`,label:g(`Conexión`),icon:`link`,key:`F1`},{to:`maps`,label:g(`Mapas`),icon:`map`,key:`⇧M`},{to:`flights`,label:g(`Vuelos`),icon:`history`,key:`F4`},{to:`vision`,label:g(`Visión`),icon:`scan-eye`,key:`F2`},{to:`autopilot`,label:g(`Autopilot`),icon:`route`,key:`F10`},{to:`assistant`,label:g(`Asistente`),icon:`message-square`,key:`F6`},{to:`settings`,label:g(`Ajustes`),icon:`settings-2`,key:`F7`}];function nf(){let e=C(`flight`).value,{main:t}=C(`deck`).value,n=C(`alerts`).value.main;if(e.source===`none`)return null;let{battery:r,link:o}=e,c=t?.does===`land`;return h(`section`,{"aria-label":i(`Vuelo en curso`),class:`grid gap-2 p-3 compact:p-2`,children:[h(`button`,{type:`button`,onClick:()=>T(`menu`),"aria-label":i(`Volver a la cabina`),title:i(`Volver a la cabina`),class:`group cut cut-8 edge relative block aspect-16/9 w-full bg-plate`,children:[h(dl,{channel:0,fill:!0}),h(`span`,{class:`absolute inset-0 flex items-center justify-center bg-night/60 opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100`,children:h(a,{name:`maximize`,size:22})}),n&&h(`span`,{class:d(`absolute inset-x-0 bottom-0 h-1`,f[n.tone])})]}),h(`p`,{class:`flex items-baseline justify-between px-0.5 font-medium text-sm tabular-nums compact:grid compact:justify-center compact:text-center compact:text-xs`,children:[h(`span`,{class:o.tone===`ok`?void 0:m[o.tone],children:o.text||(e.airborne==null?e.name:p(e.airborne))}),r?.percent!=null&&h(`span`,{class:r.tone===`ok`?`text-paper-2`:m[r.tone],children:[s(r.percent),` %`]})]}),t&&c&&h(`button`,{type:`button`,onClick:()=>T(`main`,{does:`land`}),"aria-disabled":!t.can,title:t.why??void 0,class:`cut cut-8 flex h-11 w-full items-center justify-center gap-2.5 bg-paper font-semibold text-ink hover:bg-paper-2`,children:[h(a,{name:`plane-landing`}),h(`span`,{class:`compact:sr-only`,children:t.label})]})]})}function rf({page:e}){let{unseen:t,update:n}=C(`view`).value;return h(`aside`,{"aria-label":`Cometa`,class:`flex w-53 shrink-0 flex-col border-line border-r bg-plate compact:w-22`,children:[h(`div`,{class:`flex h-22 shrink-0 items-center gap-3 px-5 compact:h-16 compact:justify-center compact:px-0`,children:[h(u,{size:26}),h(`span`,{class:`display text-d1 compact:sr-only`,children:`Cometa`})]}),h(`nav`,{"aria-label":i(`Menú`),class:`no-scrollbar min-h-0 flex-1 overflow-y-auto`,children:tf.map(({to:n,label:r,icon:o,key:s})=>{let c=n===e;return h(`button`,{type:`button`,"aria-current":c?`page`:void 0,title:`${i(r)} (${s})`,onClick:()=>T(`page`,{to:n}),class:d(`relative flex h-12 w-full items-center gap-3.5 px-5 font-medium transition-colors`,`compact:h-14 compact:flex-col compact:justify-center compact:gap-1 compact:px-1 compact:text-xs`,c?`bg-plate-3 text-paper before:absolute before:inset-y-0 before:left-0 before:w-0.75 before:bg-flare`:`text-paper-2 hover:bg-plate-2 hover:text-paper`),children:[h(a,{name:o}),h(`span`,{class:`truncate`,children:i(r)}),n===`settings`&&!!t&&h(`span`,{role:`img`,"aria-label":i(`~ avisos sin ver`,t),class:`ml-auto size-1.75 rotate-45 bg-amber compact:absolute compact:top-2.5 compact:right-6 compact:ml-0`})]},n)})}),n&&h(`button`,{type:`button`,title:i(`Actualizar a la versión ~`,n),onClick:()=>T(`page`,{to:`settings`,at:`system`}),class:`flex h-11 shrink-0 items-center gap-3 px-5 text-left text-paper-2 text-sm hover:bg-plate-2 hover:text-paper compact:justify-center compact:px-1`,children:[h(a,{name:`download`,size:18,class:`text-ice`}),h(`span`,{class:`truncate compact:sr-only`,children:i(`Actualizar a ~`,n)})]}),h(nf,{})]})}var af={connect:()=>A(()=>import(`./Connect.js`),__vite__mapDeps([0,1,2]),import.meta.url),maps:()=>A(()=>import(`./Maps.js`),__vite__mapDeps([3,1,2,4,5,6,7,8]),import.meta.url),flights:()=>A(()=>import(`./Flights.js`),__vite__mapDeps([9,1]),import.meta.url),vision:()=>A(()=>import(`./Vision.js`),__vite__mapDeps([10,1]),import.meta.url),autopilot:()=>A(()=>import(`./Autopilot.js`),__vite__mapDeps([11,1]),import.meta.url),assistant:()=>A(()=>import(`./Assistant.js`),__vite__mapDeps([12,1]),import.meta.url),settings:()=>A(()=>import(`./Settings.js`),__vite__mapDeps([13,1]),import.meta.url)};function of({page:t}){let[n,r]=l();return e(()=>{let e=!0;return af[t]().then(n=>e&&r({page:t,Screen:n.default})),()=>{e=!1}},[t]),n?h(n.Screen,{},n.page):h(`main`,{class:`flex-1`})}function sf(){let n=t(null);return e(()=>n.current?.showModal(),[]),h(`dialog`,{ref:n,onCancel:e=>e.preventDefault(),class:`fixed inset-0 m-0 flex h-screen w-screen items-center justify-center gap-4 bg-night/90`,children:[h(a,{name:`loader-circle`,class:`animate-spin`}),h(`p`,{class:`font-medium`,children:D.value?i(`Cerrando Cometa…`):i(`Cometa no responde. Reconectando…`)})]})}var cf=document.getElementById(`app`);new URLSearchParams(location.search),await te(),await y(C(`view`).value.lang),C(`view`).subscribe(({lang:e})=>void(e!==document.documentElement.lang&&y(e))),function(){let e=document.documentElement,t=t=>{let n=/^[a-z0-9]$/i.test(t.key)?t.key.toUpperCase():/^(?:Key|Digit)(.)$/.exec(t.code)?.[1]??(t.key===` `?`Space`:t.key),r=t.type===`keydown`;e.classList.remove(`pad`),r?j.add(n):j.delete(n),n===`Meta`&&!r&&j.clear();let{layer:i}=e.dataset,a=rr(t.target);n===`Escape`&&r&&ir()?t.preventDefault():((i===`cockpit`&&!a&&/^(Arrow|Tab$|Space$)/.test(n)||/^F\d+$/.test(n))&&t.preventDefault(),i===`dialog`&&r&&!a&&/^Arrow(Left|Right)$/.test(n)&&cr(n===`ArrowLeft`?`left`:`right`),w({t:`key`,k:n,d:r,r:t.repeat,shift:t.shiftKey,ctrl:t.ctrlKey,alt:t.altKey,meta:t.metaKey,typing:a}))};ne(cr),addEventListener(`pointerdown`,()=>e.classList.remove(`pad`),!0),addEventListener(`keydown`,t,!0),addEventListener(`keyup`,t,!0),addEventListener(`blur`,ur),addEventListener(`focus`,N),addEventListener(`focusin`,N),addEventListener(`focusout`,N),document.addEventListener(`visibilitychange`,()=>document.hidden&&ur()),M.subscribe(N);let n=0;setInterval(()=>{(j.size||M.value||++n%20==0)&&N()},lr)}(),n(h(function(){let{page:t,still:n}=C(`view`).value,r=C(`confirm`).value,i=!!C(`practice`).value?.paused;return e(()=>{let e=document.documentElement;e.dataset.layer=r?`dialog`:t||i?`page`:`cockpit`,e.classList.toggle(`still`,n)},[t,n,r,i]),h(c,{children:[t?h(`div`,{class:`flex h-full`,children:[h(rf,{page:t}),h(of,{page:t}),h(le,{class:`right-4 bottom-12 max-w-120 justify-items-end!`})]}):h(ef,{}),h(ue,{}),(!x.value||D.value)&&h(sf,{})]})},{}),cf);