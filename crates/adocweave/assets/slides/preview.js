/* Live preview instrumentation, separate from static and served slide bundles. */
(() => {
  "use strict";
  // Speaker iframes are controlled by reveal.js and never drive live reload.
  if (window.parent !== window) return;
  const generation = Number(document.querySelector('meta[name="adocweave-preview-generation"]').content);
  const display = document.querySelector(".slides-diagnostics");
  const printing = new URLSearchParams(location.search).has("print-pdf");
  let errors = [];
  let warnings = [];

  function showDiagnostics() {
    const message = [...errors, ...warnings].join("\n");
    if (display.textContent === message) return;
    display.textContent = message;
    display.hidden = !message;
    // The diagnostic panel shares the viewport with the presentation.
    if (!printing && window.Reveal?.isReady?.()) window.Reveal.layout();
  }

  function measureSlides(slides) {
    // Reveal hides distant slides and their parent stacks. Lay them all out
    // for one synchronous read. Fragments occupy space even before appearing.
    slides.setAttribute("data-measuring", "");
    try {
      // Exiting scroll view replaces the slide elements. Read the current ones.
      return Array.from(slides.querySelectorAll("section > .slide-body"), body => ({
        body,
        // Allow one pixel for fractional layout dimensions.
        overflow: body.scrollHeight > body.clientHeight + 1,
      }));
    } finally {
      slides.removeAttribute("data-measuring");
    }
  }

  window.addEventListener("adocweave-slides-ready", () => {
    if (printing) return;
    const slides = document.querySelector(".reveal .slides");
    function measure() {
      warnings = [];
      for (const { body, overflow } of measureSlides(slides)) {
        body.toggleAttribute("data-overflow", overflow);
        if (overflow) {
          warnings.push(`slides-overflow: slide "${body.parentElement.id}" exceeds the available height`
            + " with the current fonts and aspect ratio");
        }
      }
      showDiagnostics();
    }

    let frame;
    function schedule() {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(measure);
    }
    // Custom CSS can change the space a step or the current page occupies.
    for (const event of ["slidechanged", "fragmentshown", "fragmenthidden"]) {
      window.Reveal.on(event, schedule);
    }
    window.addEventListener("resize", schedule);
    document.fonts?.addEventListener("loadingdone", schedule);
    measure();
  }, { once: true });

  let pending = false;
  async function update() {
    if (pending) return;
    pending = true;
    try {
      const event = await fetch("/events", { cache: "no-store" }).then(response => response.json());
      if (event.generation !== generation) {
        window.location.reload();
        return;
      }
      errors = event.diagnostics
        .filter(item => item.severity === "error" || item.code === "preview-build")
        .map(item => `${item.code}: ${item.message}`);
      showDiagnostics();
    } catch (_) {
      // The previous complete slide stays visible while the server reconnects.
    } finally {
      pending = false;
    }
  }
  setInterval(update, 500);
  update();
})();
