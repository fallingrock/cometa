(() => {
  // Language follows the browser unless the visitor picked one with the switch.
  const LANG_KEY = "cometa.lang";
  let storedLang = null;
  try { storedLang = localStorage.getItem(LANG_KEY); } catch {}
  const pageLang = document.documentElement.lang === "es" ? "es" : "en";
  const navLang = (navigator.languages && navigator.languages[0]) || navigator.language || "";
  const preferred = storedLang === "es" || storedLang === "en"
    ? storedLang
    : (/^es\b/i.test(navLang) ? "es" : "en");
  if (preferred !== pageLang && (pageLang === "en" || storedLang)) {
    const target = new URL(preferred === "es" ? "es/" : "../", location.href);
    target.search = location.search;
    target.hash = location.hash;
    location.replace(target.href);
    return;
  }
  document.querySelectorAll("a[hreflang]").forEach((link) => {
    link.addEventListener("click", () => {
      try { localStorage.setItem(LANG_KEY, link.getAttribute("hreflang")); } catch {}
    });
  });

  // Mobile menu: close on navigation, outside click, or Escape.
  const menu = document.querySelector("details.menu");
  if (menu) {
    menu.querySelectorAll("a").forEach((link) => {
      link.addEventListener("click", () => {
        menu.open = false;
      });
    });
    document.addEventListener("click", (event) => {
      if (menu.open && !menu.contains(event.target)) menu.open = false;
    });
    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && menu.open) {
        menu.open = false;
        menu.querySelector("summary")?.focus();
      }
    });
  }

  // Hero view tabs.
  const tabs = Array.from(document.querySelectorAll('.view-tabs [role="tab"]'));
  const selectTab = (tab, moveFocus) => {
    tabs.forEach((item) => {
      const selected = item === tab;
      item.setAttribute("aria-selected", selected ? "true" : "false");
      item.tabIndex = selected ? 0 : -1;
      const panel = document.getElementById(item.getAttribute("aria-controls"));
      if (panel) panel.hidden = !selected;
    });
    if (moveFocus) tab.focus();
  };
  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => selectTab(tab, false));
    tab.addEventListener("keydown", (event) => {
      let next = null;
      if (event.key === "ArrowRight") next = (index + 1) % tabs.length;
      else if (event.key === "ArrowLeft") next = (index - 1 + tabs.length) % tabs.length;
      else if (event.key === "Home") next = 0;
      else if (event.key === "End") next = tabs.length - 1;
      if (next !== null) {
        event.preventDefault();
        selectTab(tabs[next], true);
      }
    });
  });

  // Scroll reveal: gentle entrance once per block; reduced motion shows everything.
  const reveals = Array.from(document.querySelectorAll("[data-reveal]"));
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (!reveals.length) {
    // nothing to reveal
  } else if (reduceMotion || !("IntersectionObserver" in window)) {
    reveals.forEach((el) => el.classList.add("in"));
  } else {
    const io = new IntersectionObserver((entries) => {
      entries.forEach((entry) => {
        if (!entry.isIntersecting) return;
        entry.target.classList.add("in");
        io.unobserve(entry.target);
      });
    }, { rootMargin: "0px 0px -8% 0px", threshold: 0.08 });
    reveals.forEach((el) => io.observe(el));
  }

  const replay = document.getElementById("replay");
  if (replay) initReplay(replay);
})();

function parseFlightCsv(text) {
  const lines = text.trim().split(/\r?\n/);
  const header = lines.shift().split(",");
  return lines
    .filter((line) => line.trim() !== "")
    .map((line) => {
      const cells = line.split(",");
      const row = {};
      header.forEach((key, index) => {
        row[key] = Number(cells[index]);
      });
      return {
        ts: row.ts,
        lat: row.lat,
        lon: row.lon,
        alt: row.alt_m,
        batt: row.batt_soc,
        speed: row.speed_ms,
        link: row.link_age_ms,
      };
    });
}

function formatClock(seconds) {
  const whole = Math.max(0, Math.floor(seconds + 1e-6));
  return `${String(Math.floor(whole / 60)).padStart(2, "0")}:${String(whole % 60).padStart(2, "0")}`;
}

async function initReplay(section) {
  const isEs = section.dataset.lang === "es";
  const consoleEl = section.querySelector(".console");
  let rows;
  try {
    const response = await fetch(section.dataset.csv);
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    rows = parseFlightCsv(await response.text());
  } catch {
    section.classList.add("replay-error");
    consoleEl?.setAttribute(
      "data-error",
      isEs ? "No se han podido cargar los datos del vuelo de ejemplo." : "The sample flight data could not be loaded.",
    );
    return;
  }
  if (!rows || rows.length < 2) return;

  const duration = rows[rows.length - 1].ts - rows[0].ts || rows.length - 1;
  const times = rows.map((row) => row.ts - rows[0].ts);
  const $ = (selector) => section.querySelector(selector);

  const range = $("#replay-range");
  const playBtn = $("#replay-play");
  const clock = $("#map-clock");
  const timeLabel = $("#replay-time");
  const coords = $("#map-coords");
  const out = {
    alt: $("#val-alt"),
    speed: $("#val-speed"),
    batt: $("#val-batt"),
    link: $("#val-link"),
    chartAlt: $("#chart-alt"),
    chartBatt: $("#chart-batt"),
    chartLink: $("#chart-link"),
  };

  // Project the real lat/lon samples into the SVG map viewBox.
  const width = 600;
  const height = 430;
  const pad = { left: 48, right: 48, top: 58, bottom: 44 };
  const lat0 = rows.reduce((sum, row) => sum + row.lat, 0) / rows.length;
  const metersPerLon = Math.cos((lat0 * Math.PI) / 180) * 111320;
  const rawPoints = rows.map((row) => ({ x: row.lon * metersPerLon, y: -row.lat * 110540 }));
  const minX = Math.min(...rawPoints.map((p) => p.x));
  const maxX = Math.max(...rawPoints.map((p) => p.x));
  const minY = Math.min(...rawPoints.map((p) => p.y));
  const maxY = Math.max(...rawPoints.map((p) => p.y));
  const spanX = maxX - minX || 1;
  const spanY = maxY - minY || 1;
  const scale = Math.min((width - pad.left - pad.right) / spanX, (height - pad.top - pad.bottom) / spanY);
  const offsetX = pad.left + (width - pad.left - pad.right - spanX * scale) / 2;
  const offsetY = pad.top + (height - pad.top - pad.bottom - spanY * scale) / 2;
  const points = rawPoints.map((p) => ({
    x: offsetX + (p.x - minX) * scale,
    y: offsetY + (p.y - minY) * scale,
  }));
  const routePath = `M${points.map((p) => `${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join("L")}`;

  const basePath = $("#route-base");
  const donePath = $("#route-done");
  const marker = $("#route-marker");
  const startDot = $("#route-start");
  const endDot = $("#route-end");
  basePath.setAttribute("d", routePath);
  donePath.setAttribute("d", routePath);
  const totalLength = donePath.getTotalLength();
  donePath.style.strokeDasharray = `${totalLength}`;
  donePath.style.strokeDashoffset = "0";
  startDot.setAttribute("cx", points[0].x.toFixed(1));
  startDot.setAttribute("cy", points[0].y.toFixed(1));
  endDot.setAttribute("cx", points[points.length - 1].x.toFixed(1));
  endDot.setAttribute("cy", points[points.length - 1].y.toFixed(1));

  // Build the three charts from the same samples.
  const chartViews = [
    { key: "alt", min: 0, max: 34, format: (v) => `${v.toFixed(1)} m` },
    { key: "batt", min: 60, max: 100, format: (v) => `${Math.round(v)} %` },
    { key: "link", min: 0, max: 80, format: (v) => `${Math.round(v)} ms` },
  ];
  const chartLeft = 2;
  const chartRight = 398;
  const chartTop = 5;
  const chartBottom = 52;
  const chartX = (t) => chartLeft + (Math.min(1, Math.max(0, t / duration)) * (chartRight - chartLeft));
  const charts = chartViews.map((cfg) => {
    const figure = section.querySelector(`.rchart[data-chart="${cfg.key}"]`);
    const y = (value) => chartBottom - ((value - cfg.min) / (cfg.max - cfg.min)) * (chartBottom - chartTop);
    const line = rows
      .map((row, i) => `${i === 0 ? "M" : "L"}${chartX(times[i]).toFixed(1)} ${y(row[cfg.key]).toFixed(1)}`)
      .join("");
    const area = `${line}L${chartX(duration).toFixed(1)} 56L${chartX(0).toFixed(1)} 56Z`;
    figure.querySelector(".chart-line").setAttribute("d", line);
    figure.querySelector(".chart-area").setAttribute("d", area);
    return {
      figure,
      cfg,
      cursor: figure.querySelector(".chart-cursor"),
      valueEl: section.querySelector(`#chart-${cfg.key}`),
      seekFromPointer: null,
    };
  });

  const sampleAt = (time) => {
    const last = rows.length - 1;
    if (time <= 0) return { ...rows[0], f: 0 };
    if (time >= duration) return { ...rows[last], f: last };
    let lo = 0;
    let hi = last;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (times[mid] <= time) lo = mid;
      else hi = mid;
    }
    const gap = times[hi] - times[lo] || 1;
    const f = (time - times[lo]) / gap;
    const a = rows[lo];
    const b = rows[hi];
    const mix = (p, q) => p + (q - p) * f;
    return {
      lat: mix(a.lat, b.lat),
      lon: mix(a.lon, b.lon),
      alt: mix(a.alt, b.alt),
      batt: mix(a.batt, b.batt),
      speed: mix(a.speed, b.speed),
      link: mix(a.link, b.link),
      f: lo + f,
    };
  };

  const render = (time) => {
    const t = Math.min(duration, Math.max(0, time));
    const s = sampleAt(t);

    out.alt.textContent = s.alt.toFixed(1);
    out.speed.textContent = s.speed.toFixed(1);
    out.batt.textContent = String(Math.round(s.batt));
    out.link.textContent = String(Math.round(s.link));

    const clockText = formatClock(t);
    clock.textContent = clockText;
    timeLabel.textContent = `${clockText} / ${formatClock(duration)}`;
    const west = isEs ? "O" : "W";
    coords.textContent = `${Math.abs(s.lat).toFixed(5)}° N · ${Math.abs(s.lon).toFixed(5)}° ${west}`;

    // Marker position between the two surrounding samples.
    const last = points.length - 1;
    const i0 = Math.min(last, Math.floor(s.f));
    const i1 = Math.min(last, i0 + 1);
    const frac = s.f - i0;
    const px = points[i0].x + (points[i1].x - points[i0].x) * frac;
    const py = points[i0].y + (points[i1].y - points[i0].y) * frac;
    marker.setAttribute("transform", `translate(${px.toFixed(1)} ${py.toFixed(1)})`);
    donePath.style.strokeDashoffset = String(totalLength * (1 - t / duration));

    charts.forEach(({ cursor, valueEl, cfg }) => {
      const cx = chartX(t);
      cursor.setAttribute("x1", cx.toFixed(1));
      cursor.setAttribute("x2", cx.toFixed(1));
      valueEl.textContent = cfg.format(s[cfg.key]);
    });

    range.value = String(Math.round(t));
    range.style.setProperty("--progress", `${((t / duration) * 100).toFixed(2)}%`);
    range.setAttribute("aria-valuetext", clockText);
  };

  let current = Math.min(194, duration);
  let playing = false;
  let rafId = 0;
  let lastFrame = 0;
  const playbackRate = 15;

  const syncPlayButton = () => {
    playBtn.setAttribute("aria-pressed", playing ? "true" : "false");
    playBtn.setAttribute(
      "aria-label",
      playing
        ? isEs
          ? "Pausar repetición"
          : "Pause replay"
        : isEs
          ? "Reproducir repetición"
          : "Play replay",
    );
  };

  const stop = () => {
    playing = false;
    cancelAnimationFrame(rafId);
    syncPlayButton();
  };

  const tick = (now) => {
    if (!playing) return;
    const dt = Math.min((now - lastFrame) / 1000, 0.1);
    lastFrame = now;
    current = Math.min(duration, current + dt * playbackRate);
    render(current);
    if (current >= duration) {
      stop();
      return;
    }
    rafId = requestAnimationFrame(tick);
  };

  playBtn.addEventListener("click", () => {
    if (playing) {
      stop();
      return;
    }
    if (current >= duration - 0.05) current = 0;
    playing = true;
    syncPlayButton();
    lastFrame = performance.now();
    rafId = requestAnimationFrame(tick);
  });

  range.max = String(duration);
  range.addEventListener("input", () => {
    stop();
    current = Number(range.value);
    render(current);
  });

  charts.forEach((chart) => {
    const seek = (event) => {
      const rect = chart.figure.getBoundingClientRect();
      const ratio = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
      current = ratio * duration;
      render(current);
    };
    chart.figure.addEventListener("pointerdown", (event) => {
      event.preventDefault();
      stop();
      chart.figure.setPointerCapture?.(event.pointerId);
      seek(event);
    });
    chart.figure.addEventListener("pointermove", (event) => {
      if (event.buttons === 1) {
        stop();
        seek(event);
      }
    });
  });

  syncPlayButton();
  render(current);
}
