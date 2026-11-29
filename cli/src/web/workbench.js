(() => {
  "use strict";
  const byId = id => document.getElementById(id);
  const form = byId("calculator");
  const mode = byId("mode");
  const expression = byId("expression");
  const submit = byId("calculate");
  const message = byId("message");
  const status = byId("status");
  const answer = byId("answer");
  const steps = byId("steps");
  const graph = byId("graph");
  const examples = document.querySelectorAll("[data-example]");
  const sources = {
    quadratic: ["solve", String.raw`\frac{x^{2}}{2}=1`],
    function: ["algebra", String.raw`f(t)=\frac{t^{2}}{2}; f(\frac{3}{2})`],
    system: ["solve", String.raw`\begin{cases} 2u+v=3 \\ u-v=1 \end{cases}`],
    radical: ["exact", String.raw`\sqrt{72} + \frac{1}{2}`],
    trig: ["algebra", String.raw`f(x)=\sin(x); f(\frac{\pi}{6})`],
    logarithm: ["algebra", "f(x)=ln(x); f(e)"],
    derivative: ["algebra", String.raw`\frac{d}{dx}{\sin(2x)+\ln(x)}`],
    integral: ["algebra", String.raw`\int_{0}^{\pi}{\sin(x)}\,dx`],
    substitution: ["algebra", String.raw`\int{x\exp(x^{2})}\,dx`],
    parts: ["algebra", String.raw`\int{x\exp(x)}\,dx`],
  };

  function math(target, source) {
    target.textContent = source;
    if (!globalThis.katex) return;
    try {
      globalThis.katex.render(source, target, {displayMode: true, throwOnError: true, trust: false});
    } catch {
      target.textContent = source;
    }
  }

  function clear() {
    status.hidden = true;
    answer.hidden = true;
    byId("steps-panel").hidden = true;
    byId("graph-panel").hidden = true;
    graph.removeAttribute("srcdoc");
    steps.replaceChildren();
  }

  function describe(text, error = false) {
    message.hidden = false;
    message.classList.toggle("error", error);
    message.textContent = text;
  }

  async function calculate() {
    if (submit.disabled) return;
    clear();
    submit.disabled = mode.disabled = expression.readOnly = true;
    examples.forEach(button => { button.disabled = true; });
    describe("計算と検算を実行しています…");
    try {
      const response = await fetch("/api/calculate", {
        method: "POST",
        headers: {"Content-Type": "application/json"},
        body: JSON.stringify({mode: mode.value, expression: expression.value}),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error);
      message.hidden = true;
      status.hidden = false;
      status.textContent = result.status;
      answer.hidden = false;
      math(answer, result.answer);
      for (const source of result.steps) {
        const row = document.createElement("li");
        const formula = document.createElement("div");
        formula.className = "math";
        math(formula, source);
        row.append(formula);
        steps.append(row);
      }
      for (const label of result.normalized) {
        const row = document.createElement("li");
        row.className = "step-text";
        row.textContent = label;
        steps.append(row);
      }
      byId("no-steps").hidden = steps.childElementCount !== 0;
      byId("steps-panel").hidden = false;
      if (result.graph) {
        graph.srcdoc = result.graph;
        byId("graph-panel").hidden = false;
      }
    } catch (error) {
      describe(error.message || "計算を完了できませんでした。", true);
    } finally {
      submit.disabled = mode.disabled = expression.readOnly = false;
      examples.forEach(button => { button.disabled = false; });
    }
  }

  form.addEventListener("submit", event => {
    event.preventDefault();
    calculate();
  });
  function changed() {
    clear();
    describe("入力が変わりました。計算するボタンで結果を更新できます。");
  }
  expression.addEventListener("input", changed);
  mode.addEventListener("change", changed);
  for (const button of examples) {
    button.addEventListener("click", () => {
      [mode.value, expression.value] = sources[button.dataset.example];
      form.requestSubmit();
    });
  }
  form.requestSubmit();
})();
