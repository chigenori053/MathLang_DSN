(() => {
  "use strict";

  const graph = JSON.parse(document.getElementById("graph-data").textContent);
  const canvas = document.getElementById("plot");
  const ctx = canvas.getContext("2d");
  const palette = ["#66e0c6", "#ffc579"];
  const legendColors = ["#087a6a", "#92500d"];

  document.getElementById("title").textContent = graph.title;
  document.getElementById("status").textContent = graph.status;
  canvas.setAttribute("aria-label", graph.title + "。" + graph.status);
  const legend = document.getElementById("series");
  graph.series.forEach((series, index) => {
    const item = document.createElement("li");
    const key = document.createElement("span");
    key.className = index === 0 ? "key" : "key second";
    key.style.color = legendColors[index];
    key.setAttribute("aria-hidden", "true");
    item.append(key, document.createTextNode(series.label));
    if (series.kind === "line") {
      const [a, b, c] = series.coefficients;
      if (a === 0 && b === 0) {
        const detail = document.createElement("span");
        detail.className = "detail";
        detail.textContent = c === 0 ? "恒等式（全平面）" : "矛盾式（該当する点なし）";
        item.append(detail);
      }
    }
    legend.append(item);
  });
  if (graph.points.length) {
    document.getElementById("point-panel").hidden = false;
    document.getElementById("point-title").textContent = graph.points[0].kind;
    for (const point of graph.points) {
      const item = document.createElement("li");
      item.textContent = graph.axes.map((axis, i) =>
        axis + (point.exact[i].startsWith("≈") ? " " : " = ") + point.exact[i]).join("、");
      document.getElementById("points").append(item);
    }
  }
  if (graph.interval) {
    const [lower, upper] = graph.interval.labels;
    document.getElementById("interval-panel").hidden = false;
    document.getElementById("interval-limits").textContent = `下限 ${lower} → 上限 ${upper}`;
  }

  function valueAt(coefficients, x) {
    return coefficients.reduceRight((value, coefficient) => value * x + coefficient, 0);
  }

  function scientificValue(node, x, barriers) {
    const {op, args} = node;
    const child = part => scientificValue(part, x, barriers);
    switch (op) {
      case "integer": return args;
      case "variable": return x;
      case "pi": return Math.PI;
      case "e": return Math.E;
      case "neg": return -child(args);
      case "add": return child(args[0]) + child(args[1]);
      case "sub": return child(args[0]) - child(args[1]);
      case "mul": return child(args[0]) * child(args[1]);
      case "div": {
        const numerator = child(args[0]);
        const denominator = child(args[1]);
        barriers.push(denominator);
        return numerator / denominator;
      }
      case "pow": return child(args[0]) ** child(args[1]);
      case "sqrt": return Math.sqrt(child(args));
      case "sin": return Math.sin(child(args));
      case "cos": return Math.cos(child(args));
      case "exp": return Math.exp(child(args));
      case "ln":
      case "log": {
        const input = child(args);
        barriers.push(input);
        if (input <= 0 || !Number.isFinite(input)) return NaN;
        return op === "ln" ? Math.log(input) : Math.log10(input);
      }
      case "tan": {
        const angle = child(args);
        const cosine = Math.cos(angle);
        barriers.push(cosine);
        return Math.tan(angle);
      }
      default: return NaN;
    }
  }

  function curveSample(series, x) {
    const barriers = [];
    if (series.domain && !Number.isFinite(scientificValue(series.domain, x, barriers))) {
      return {value: NaN, barriers};
    }
    const value = series.kind === "scientific"
      ? scientificValue(series.expression, x, barriers)
      : valueAt(series.coefficients, x);
    return {value, barriers};
  }

  function range(values) {
    const min = Math.min(-4, ...values);
    const max = Math.max(4, ...values);
    const padding = (max - min) * 0.08;
    return [min - padding, max + padding];
  }

  function initialBounds() {
    const xs = graph.points.map(point => point.coordinates[0]);
    if (graph.interval) xs.push(...graph.interval.coordinates);
    const ys = graph.points.map(point => point.coordinates[1]);
    for (const series of graph.series) {
      if (series.kind !== "line") continue;
      const [a, b, c] = series.coefficients;
      if (Math.abs(a) >= Math.abs(b) && a !== 0) xs.push(c / a);
      else if (b !== 0) ys.push(c / b);
    }
    const x = range(xs);
    for (const series of graph.series) {
      if (series.kind === "line") continue;
      const samples = [];
      for (let i = 0; i <= 64; i++) {
        const sample = curveSample(series, x[0] + (x[1] - x[0]) * i / 64).value;
        if (Number.isFinite(sample)) samples.push(sample);
      }
      if (series.kind === "scientific") samples.sort((a, b) => a - b);
      const trim = series.kind === "scientific" ? Math.floor(samples.length * 0.05) : 0;
      ys.push(...samples.slice(trim, samples.length - trim));
    }
    return [x, range(ys)];
  }

  const initial = initialBounds();
  let zoom = 0;
  const zoomIn = document.getElementById("zoom-in");
  const zoomOut = document.getElementById("zoom-out");

  function zoomedRange([min, max]) {
    const center = (min + max) / 2;
    const radius = (max - min) / 2 * 1.5 ** zoom;
    return [center - radius, center + radius];
  }

  function ticks(min, max, count) {
    const ideal = (max - min) / count;
    const base = 10 ** Math.floor(Math.log10(ideal));
    const step = [1, 2, 5, 10].find(value => value * base >= ideal) * base;
    const first = Math.ceil(min / step);
    return Array.from({length: Math.max(0, Math.floor(max / step) - first + 1)}, (_, i) => (first + i) * step);
  }

  function tickLabel(value) {
    return value === 0 ? "0" : Number(value.toPrecision(4)).toString();
  }

  function draw() {
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    if (width < 120 || height < 100) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    const left = 77, top = 32, right = width - 22, bottom = height - 46;
    const [x, y] = initial.map(zoomedRange);
    const X = value => left + (value - x[0]) / (x[1] - x[0]) * (right - left);
    const Y = value => bottom - (value - y[0]) / (y[1] - y[0]) * (bottom - top);

    function line(x1, y1, x2, y2) {
      ctx.beginPath();
      ctx.moveTo(x1, y1);
      ctx.lineTo(x2, y2);
      ctx.stroke();
    }

    ctx.font = "12px system-ui, sans-serif";
    ctx.fillStyle = "#c1d4e2";
    ctx.strokeStyle = "#30485c";
    ctx.textAlign = "center";
    for (const value of ticks(...x, Math.max(3, Math.floor((right - left) / 85)))) {
      const xpos = X(value);
      line(xpos, top, xpos, bottom);
      ctx.fillText(tickLabel(value), xpos, bottom + 18);
    }
    ctx.textAlign = "right";
    for (const value of ticks(...y, 7)) {
      const ypos = Y(value);
      line(left, ypos, right, ypos);
      ctx.fillText(tickLabel(value), left - 10, ypos + 4);
    }
    ctx.fillStyle = "#ecf5fa";
    ctx.font = "600 13px system-ui, sans-serif";
    ctx.fillText(graph.axes[1], right, 19, right - left);
    ctx.fillText(graph.axes[0], right, height - 8, right - left);

    ctx.save();
    ctx.beginPath();
    ctx.rect(left, top, right - left, bottom - top);
    ctx.clip();
    if (graph.interval) {
      const [a, b] = graph.interval.coordinates.map(X);
      ctx.fillStyle = "rgba(255, 197, 121, .14)";
      ctx.fillRect(Math.min(a, b), top, Math.abs(b - a), bottom - top);
      ctx.strokeStyle = "#ffc579";
      ctx.setLineDash([5, 4]);
      line(a, top, a, bottom);
      if (b !== a) line(b, top, b, bottom);
      ctx.setLineDash([]);
    }
    ctx.strokeStyle = "#8ba2b4";
    line(X(0), top, X(0), bottom);
    line(left, Y(0), right, Y(0));

    graph.series.forEach((series, index) => {
      ctx.strokeStyle = palette[index];
      ctx.lineWidth = index === 0 ? 2.8 : 2.2;
      ctx.setLineDash(index === 0 ? [] : [7, 4]);
      if (series.kind === "line") {
        const [a, b, c] = series.coefficients;
        if (Math.abs(b) >= Math.abs(a) && b !== 0) {
          line(left, Y((c - a * x[0]) / b), right, Y((c - a * x[1]) / b));
        } else if (a !== 0) {
          line(X((c - b * y[0]) / a), bottom, X((c - b * y[1]) / a), top);
        }
      } else {
        ctx.beginPath();
        const steps = Math.ceil(right - left);
        let previous;
        for (let i = 0; i <= steps; i++) {
          const sample = x[0] + (x[1] - x[0]) * i / steps;
          const current = curveSample(series, sample);
          if (!Number.isFinite(current.value) || current.barriers.some(v => v === 0 || !Number.isFinite(v))) {
            previous = undefined;
            continue;
          }
          const pos = [X(sample), Y(current.value)];
          const split = !previous || current.barriers.some((v, index) =>
            Math.sign(v) !== Math.sign(previous.barriers[index]));
          if (split) ctx.moveTo(...pos);
          else ctx.lineTo(...pos);
          previous = current;
        }
        ctx.stroke();
      }
    });

    ctx.setLineDash([]);
    ctx.lineWidth = 2;
    ctx.fillStyle = "#f7fbff";
    ctx.strokeStyle = "#112437";
    for (const point of graph.points) {
      const [px, py] = point.coordinates;
      ctx.beginPath();
      ctx.arc(X(px), Y(py), 5.5, 0, 2 * Math.PI);
      ctx.fill();
      ctx.stroke();
    }
    ctx.restore();
  }

  function setZoom(value) {
    zoom = Math.max(-8, Math.min(8, value));
    zoomIn.disabled = zoom === -8;
    zoomOut.disabled = zoom === 8;
    draw();
  }
  zoomIn.addEventListener("click", () => setZoom(zoom - 1));
  zoomOut.addEventListener("click", () => setZoom(zoom + 1));
  document.getElementById("reset").addEventListener("click", () => setZoom(0));
  new ResizeObserver(draw).observe(canvas);
  draw();
})();
